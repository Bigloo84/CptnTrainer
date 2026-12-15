# Audit crashs post-3.4.1 — preuves, analyse, plan de fix

Audit du 2026-12-15. Aucun code modifié — analyse seule.

---

## 1. Ce que les logs prouvent (pas des hypothèses)

### Chronologie mesurée dans launcher.log
Chaque session depuis le déploiement suit le même schéma :
`Play → ped is there → pins restaurés (updates 47-542) → crash`.
Le trainer **fonctionne** pendant des centaines de frames : les natives de
restauration des pins (stamina, focus, seatbelt, crim_status, relationship)
s'exécutent sans rien casser. Le crash survient **après**, parfois à
l'usage (black hole, heal), parfois sans action visible.

### Les crashs sont DANS notre DLL — preuve directe
```
larp: first-chance exception 0xc0000005 at version.dll+0xd0b2b (read 0xa4: nothing mapped there)
larp: unhandled exception 0xc0000005 at winmm.dll+0x1ba0b0 (read 0xa7) — chaîne complète dans notre module
winmm.dll+0x178c67 / +0x18517e : read 0x17b28a42 — DEUX fois la même adresse sauvage
```
(version.dll / winmm.dll sont les noms sous lesquels le runtime charge notre
CptnTrainer.dll — confirmé par les frames `game actions` juste avant.)

### La signature des fautes est très parlante
- `read 0xa4`, `read 0x124`, `read 0xa7` : lecture d'un **champ de struct à
  petit offset depuis un pointeur nul ou sauvage** — le schéma classique
  « on a suivi un pointeur de la mémoire du jeu qui ne pointe vers rien ».
- `read 0x17b28a42` deux fois, déterministe : cette valeur ressemble à un
  **hash/clé de modèle utilisé comme pointeur** — pas une adresse (trop
  petite, non alignée, identique d'une session à l'autre).
- `execute 0x25396079 (reserved, never committed)` deux fois : un saut vers
  de la mémoire non commise — appel de fonction à travers une vtable/pointeur
  de fonction lu dans une structure invalide.

### Ce qui a été éliminé
- Le vehguard sur les natives : retiré, les crashs **continuent** — ce
  n'était pas (ou plus) la cause. Les sessions de 01:16/01:35/02:27 UTC
  tournent la build sans guard et crashent pareil.
- La sonde paint : désactivée (confirmé dans le binaire et les logs —
  le message « probe is off » apparaît) — pas elle.
- Les natives de pins : elles passent (des centaines de frames de logs).

---

## 2. L'audit du diff 3.8.1 stable → actuel

### Changements structurels majeurs (les 917 insertions + mes correctifs)

| Zone | Changement | Actif quand | Verdict |
|---|---|---|---|
| wallet.rs | **NOUVEAU chemin de paiement direct** : 4 nouvelles RVA (CASH_GETTER, PED_ENTITY, INVENTORY_CASH, PAY) + 4 signatures | **le keeper lock cash/bank tourne toutes les 60 frames dès l'entrée dans le monde, et lock_cash PERSISTE entre sessions** | ⚠️ **suspect n°1** |
| wallet.rs PAY_RVA | appel interne à 6 arguments `(query, transaction*, item, amount, reason, flags)` — écritures dans le système de paiement du jeu | à chaque top-up du lock, à chaque ajout de cash (money gun, grants) | ⚠️ écritures sauvages possibles |
| metaped.rs | resolve/meta/remove/resident/request via guard (maintenant passthrough) | bodyshape s'identifie à l'entrée (« the ped played is Jason ») | le commentaire de l'édition dit lui-même : « its walk of a streaming ECS chain faulting **was the deep half's crash** » — le chemin est **connu pour faulter** |
| scriptthread.rs | scan TLS 64→128, gate vtable, accessor via guard | toutes les machines de spawn | lectures seules, risque faible |
| CREATE_PED | hash changé vers la valeur Kerosene | spawns de peds seulement | pas actif au repos |
| learn_rot_units | lecture caméra chaque frame jusqu'à apprentissage | premières secondes | lectures seules — sain (appris : radians, cohérent avec le fix caméra) |
| vehguard asm | reste sur appels internes (passthrough sans handler) | partout | l'asm est correcte, les tests passent — neutre |

### La contradiction centrale résolue
L'édition parallèle a ajouté le guard **parce que** ces chemins faulent
(« was the deep half's crash » dans metaped). Retirer le guard a rouvert
les fautes ; garder le guard cassait le runtime. **Aucune des deux options
n'est acceptable** — la seule issue est que ces chemins arrêtent de faulter,
c'est-à-dire validation des pointeurs à chaque étape au lieu de confiance
aveugle dans les layouts de la build console.

### Pourquoi la 3.8.1 ne crashait pas au repos
Les chemins qui faulent maintenant **n'existaient pas ou ne tournaient pas**
en 3.8.1 : le paiement direct (lock cash par keeper), le scan vshop plus
actif, les reprises de spawn, le wallet enrichi. Les pins restaurés sont les
mêmes — ce qui a changé, c'est ce qui tourne **autour** d'eux.

---

## 3. Les quatre crashers probables, par ordre de confiance

### C1 — Le keeper lock cash/bank → chaîne de paiement directe (confiance haute)
Chaîne complète : `ped reference → entity → inventory → PAY(query, ...)`.
Chaque flèche suit un pointeur lu dans la mémoire du jeu. Sur le port, les
structures diffèrent : un maillon nul/garbage et c'est `read 0xa4`.
Pire : `PAY` **écrit** — un argument mal marshalé (6 args dont un pointeur
de transaction) écrit dans le vide. Actif dès l'entrée si lock cash/bank
était épinglé — et il persiste dans les settings.
**Vérification triviale côté utilisateur** : déverrouiller cash/bank,
redémarrer — si le crash disparaît, c'est confirmé.

### C2 — Le chemin `entity_from_handle` / scans du wallet (confiance haute)
`read 0x17b28a42` en double — cette routine lit la table d'entités du jeu.
Si la table est structurée différemment sur le port, handle → hash lu comme
pointeur. Utilisée par le scan du wallet ET les machines.

### C3 — metaped resolve/ECS walk (confiance moyenne-haute)
Documenté comme fautif par l'édition elle-même. Tourne à l'identification
du bodyshape à l'entrée dans le monde. `read 0x124` colle au pattern.

### C4 — Saut vers mémoire non commise (confiance moyenne)
`execute 0x25396079` — un appel indirect vers du non-commité : vtable lue
dans une struct invalide. Le gate vtable de scriptthread valide contre
l'image du titre — mais d'autres appels indirects n'ont pas ce gate.

---

## 4. PLAN DE FIX — sans toucher aux systèmes éprouvés

### Vague 1 — immobiliser les suspects (testable en une session)
1. **Validation de chaîne dans le paiement** : chaque flèche
   ped→entity→inventory→pay vérifie que le pointeur est non-nul, aligné,
   et dans une plage mémoire plausible (comme le gate vtable) ; tout maillon
   invalide = abandon silencieux + log, jamais d'appel.
2. **Lock cash/bank : passer en mode lecture seule** — le keeper compare
   mais ne paie plus automatiquement tant que C1 n'est pas prouvé fixé
   (ou : top-up via l'ANCIEN chemin de grant, celui qui marchait en 3.8.x).
3. **Validation dans entity_from_handle** : le résultat doit être dans la
   plage de la table d'entités attendue ; un hash-like (< 0x1_0000_0000 ou
   non aligné) = rejet.
4. **Test utilisateur de confirmation** : session avec locks désactivés →
   si stable, C1/C2 confirmés.

### Vague 2 — durcir les marches de pointeurs
5. metaped resolve/meta : valider chaque pointeur de la chaîne ECS avant
   de suivre (même discipline que le gate vtable — plage de l'image ou
   plage heap plausible), abandon propre sinon.
6. Inventaire de **tous** les appels indirects (vtable, pointeurs de
   fonction lus dans la mémoire du jeu) — chacun reçoit le gate
   « dans l'image du titre » avant appel (généraliser le pattern
   scriptthread).
7. Examen des marshalling 6+ args (PAY, REQUEST) — vérification croisée
   avec les appels de référence Kerosene/chiev-vi, un par un.

### Vague 3 — observabilité (pour ne plus jamais diagnostiquer à l'aveugle)
8. **Crash-trap interne au trainer** : un vectored handler placé en DERNIER
   (jamais devant le runtime), qui ne fait qu'écrire RIP/module/offset +
   les 8 derniers logs dans `%TEMP%\CptnTrainer-actions\crash.txt` puis
   passe la main — zéro redirection, zéro interférence. Les offsets se
   symbolisent avec le PDB (l'outil existe déjà : pdbtool).
9. Log d'entrée/sortie des chemins internes (pay, resolve) — une ligne par
   appel suffit pour savoir lequel tue.
10. Conserver pdbtool + la procédure de symbolisation dans AGENTS.md.

### Gates de validation
- Session de 10 minutes au repos sans crash (le crash actuel survient en
  1-3 minutes) ;
- puis black hole / guns / heal / locks réactivés un par un ;
- 130+ tests verts, zéro warning, build racine+injecteur, byte-identique.

### Ce qu'on ne touche PAS
- Les machines de création validées octet par octet (spawn vehicule/ped/objet) ;
- l'invoker natif direct restauré (c'est le modèle stable 3.8.x) ;
- le mod shop core, le spooner lifecycle, la météo, les densités.
