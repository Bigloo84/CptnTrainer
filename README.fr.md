<div align="center">

[English](README.md) | [Türkçe](README.tr.md) | **Français** | [Español](README.es.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md)

# CptnTrainer

**Un trainer en jeu autonome pour Windows.**

Injectez, appuyez sur `F4`, `INSERT`, ou `RB + A` sur une manette et contrôlez le jeu depuis un menu complet, directement dans le jeu.

![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Stars](https://img.shields.io/github/stars/CptnMathh/CptnTrainer?style=flat-square)
![Issues](https://img.shields.io/github/issues/CptnMathh/CptnTrainer?style=flat-square)

Si ce projet vous est utile, pensez à laisser une étoile. Cela fait vivre le travail.

Discord : [https://discord.gg/YJQW9bHbxh](https://discord.gg/3skm5dxXZq)

# DÉMO

**[▶ Voir le trainer dans la démo interactive en ligne](https://cptnmathh.github.io/CptnTrainer/)**

Vous pouvez prévisualiser tout le menu ici — désolé, ça ne donne pas d'argent dans la vraie vie... WIP

</div>

# LE PROJET EST MAINTENANT OPEN SOURCE, CONSTRUISONS-LE ENSEMBLE !!
> [!WARNING]
> Pour toute merge request, gardez en tête :
> Optimisé, sécurisé contre les crashs, fonctionnel sur tous les ports, navigation du menu toujours organisée, en gardant cette logique : l'utile d'abord, l'inutile en dessous (n'oubliez pas le tag [WIP] si besoin, traduisez pour toutes les langues).
> Expliquez ce que contient votre merge request et comment — c'est plus facile pour moi de comprendre vite ce que vous avez fait.
---

## Sommaire

- [Vue d'ensemble](#vue-densemble)
- [Utilisation](#utilisation)
- [Support des manettes](#support-des-manettes)
- [Fonctionnalités](#fonctionnalités)
  - [Menu](#menu)
  - [Joueur](#joueur)
  - [NPC](#npc)
  - [Armes](#armes)
  - [Véhicules](#véhicules)
  - [Téléportation](#téléportation)
  - [Monde](#monde)
  - [Panneaux en surimpression](#panneaux-en-surimpression)
  - [Injecteur](#injecteur)
- [Statut](#statut)
- [Retours](#retours)

---

## Vue d'ensemble

CptnTrainer est un injecteur autonome qui charge une DLL de trainer dans un `.exe` en cours d'exécution et ouvre un menu complet directement dans le jeu.

- Aucun fichier du jeu à modifier.
- Le dossier du jeu n'est pas touché.
- Aucune installation traditionnelle requise.
- Réglages, positions sauvegardées et logs stockés séparément.
- Menu complet en **anglais, français, espagnol, turc, chinois simplifié et chinois traditionnel**.

---

## Utilisation

0. Placez `CptnTrainer-Injector.exe` et `CptnTrainer.dll` dans le même dossier — n'importe quel dossier, ils doivent simplement rester ensemble. La DLL à côté de l'injecteur est toujours celle qui est injectée (l'injecteur emporte aussi une copie de secours en lui, utilisée uniquement si aucune DLL ne se trouve à côté).
1. Lancez `CptnTrainer-Injector.exe`.
2. Sélectionnez le processus du jeu en cours avec les flèches.
3. Appuyez sur `Entrée` pour injecter `CptnTrainer.dll`.
4. Ouvrez le menu en jeu :

| Appareil | Entrée |
|---|---|
| Clavier | `F4` ou `Insert` |
| Manette | `RB + A` |

> [!NOTE]
> Tous les fichiers écrits par le trainer (réglages, positions sauvegardées, logs) sont stockés dans :
>
> `%LOCALAPPDATA%\victory\CptnTrainer\`
>
> Les réglages vivent dans `CptnTrainer-Setting.toml` — un fichier TOML structuré, éditable à la main, avec valeurs typées et sections. Les écritures sont atomiques (un crash en pleine sauvegarde ne peut jamais le tronquer), un fichier corrompu est mis de côté comme sauvegarde au lieu d'être perdu, et les fichiers plats `clé=valeur` des anciennes versions migrent automatiquement au premier lancement — rien n'est perdu.

---

## Support des manettes

**Automatique** (par défaut) : la première entrée décide. Une manette XInput — les manettes Xbox et tout ce qui en émule une (Steam Input, DS4Windows) — garde le jeu sur XInput ; une manette que XInput ne voit pas — PlayStation **DualSense**, DualShock 4, Switch Pro, en Bluetooth ou USB, **sans Steam Input ni DS4Windows** — est détectée à sa première sollicitation, et le choix du backend est mémorisé entre les sessions. Les joueurs clavier-souris ne paient jamais le prix de la détection : tant qu'aucune manette ne répond, elle tourne au ralenti à un balayage par seconde.

`Paramètres → Entrée manette` peut toujours forcer un backend, à chaud, sans réinjection :

| Choix | Effet |
|---|---|
| **Automatique** | La détection ci-dessus. |
| **Manette DualSens** | Les deux backends fusionnés : les manettes XInput gardent leur mapping XInput correct, les autres manettes HID répondent via Windows.Gaming.Input. |
| **Manette Xbox** | XInput uniquement. |

- Dans le menu, tout fonctionne à la manette : navigation, `RB + A` pour ouvrir/fermer, clic du stick droit pour étoiler les favoris, défilement au stick avec des deadzones correctes.
- Brancher la manette après l'injection ne pose aucun problème — les manettes sont redétectées en continu.

---

## Fonctionnalités

### Menu

Un menu réorganisé autour des fonctionnalités les plus utilisées :

**Favoris → Joueur → Véhicule → NPC → Armes → Téléportation → Monde → Météo et heure → Fun → Divers → Réglages**

La navigation, comme vous l'aimez :

- **Clavier** — flèches, Entrée, Retour arrière et Suppr.
- **Manette** — croix directionnelle et A/B, `Y` pour les favoris, `RB + A` pour ouvrir/fermer.
- **Souris** — support complet : survol, clic, défilement à la molette, curseurs. Les clics destinés à vos autres fenêtres passent normalement — le trainer ne piège jamais votre curseur.

Outils intégrés :

- **Recherche** — `Ctrl+F` cherche chaque cheat, véhicule, arme et lieu, où que vous soyez.
- **Favoris** — étoilez n'importe quelle ligne avec `F3`, `F`, le `Y` de la manette ou un clic du bouton du milieu : elle passe en tête de sa page et rejoint la page Favoris, conservée entre les sessions.
- **Trois dispositions** — la liste classique, le style à rail d'icônes fait pour la manette, et le panneau PC (colonnes, curseurs, pensé pour la souris).
- **Personnalisation poussée** — thèmes de couleur, taille du menu, densité des lignes, opacité, bannière, style des interrupteurs, et un curseur de taille des images (50–300 %) avec aperçu en direct.
- **Images haute définition** — véhicules, armes, portraits de NPC et animaux rendus depuis des sources pleine résolution, nets même en grande taille.
- **Six langues** — le menu entier (pages, boutons, interrupteurs, textes d'aide, valeurs de choix) en anglais, français, espagnol, turc, chinois simplifié et chinois traditionnel. Les icônes ne changent jamais avec la langue.
- Menu ouvert, le jeu ne reçoit rien — les entrées clavier, souris et manette sont toutes filtrées (la manette est masquée au point exact où le jeu fusionne toutes les sources de contrôleurs : XInput, SDL et HID natif sont couverts de la même façon) — tandis que les clics et touches destinés à vos autres applications continuent de fonctionner.
- **Discord Rich Presence** — affiche le jeu dans votre statut Discord : qui vous jouez, à pied ou au volant de quoi, l'heure en jeu. Activé par défaut, un interrupteur dans Paramètres, l'application Discord doit tourner.
- **Aucun impôt sur l'entrée** — le filtrage des entrées et les balayages de hooks sont conçus pour zéro micro-saccade : rien de lourd ne tourne sur le chemin de rendu, et la souris n'est jamais routée par le trainer pendant que vous jouez.

### Joueur

- **Mode Dieu** — empêche les dégâts du joueur.
- **Soin & armure** — restaure la santé et l'armure.
- **Invisible** — cache le modèle du joueur et empêche les réactions des NPC.
- **Silencieux** — les NPC ignorent complètement le joueur.
- **Pas de ragdoll** — empêche les effets de ragdoll.
- **Endurance illimitée**.
- **Niveau de recherche** — contrôle le niveau de recherche.
- **Attributs du personnage** — édite les attributs de Lucia et Jason :
  - Santé max
  - Endurance max
  - Focus max
  - Valeurs de 0 à 100, par pas de 10.
- **Noclip** — déplacez-vous librement dans le monde.
  - Contrôles clavier.
  - Support manette : stick gauche pour le mouvement, stick droit et gâchettes pour le vertical.
- **Super saut** — réglez la hauteur de saut d'une simple marche jusqu'à un toit : le saut du jeu est intercepté et porté vers le haut, l'atterrissage amorti, et les dégâts de chute supprimés pendant ce temps.

#### Silhouette

Un éditeur de corps complet pour Jason et Lucia, dans `Joueur → Personnage et argent → Silhouette` :

- **36 contrôles individuels** sur six pages de parties du corps — Poitrine, Ventre & taille, Hanches & fesses, Jambes, Bras & épaules, Dos & nuque — graisse et muscle par partie, plus des formes que les macros ne peuvent atteindre (taille/hauteur/écartement/rondeur de poitrine, largeur des hanches, volume des fesses, biceps, triceps…).
- **Macros graisse / muscle** — un curseur déplace ensemble tous les contrôles de sa catégorie ; les pages de parties affinent ensuite. La macro montre toujours la moyenne honnête de sa catégorie.
- Ajustement en direct avec Gauche/Droite, par pas de 5 % de **-100 % à +150 %** — appliqué par-dessus la silhouette propre du personnage, capturée une fois et restaurée partie par partie quand un curseur revient à zéro.
- **Tout persiste entre les sessions, par personnage** — la silhouette de Jason et celle de Lucia sont indépendantes, écrites dans le fichier de réglages dès qu'un curseur bouge ; une réinjection ne prend jamais un corps remodelé pour le corps naturel.
- **Réinitialiser le corps** — tous les curseurs des deux personnages remis à zéro en une pression.
- Jason et Lucia uniquement — un modèle échangé n'est jamais remodelé.

#### Gestion de l'argent

- **Liquide** — le nombre affiché est la cible ; Entrée le synchronise par le système de récompense natif du jeu.
- **Verrouiller cash & banque** — les valeurs ne bougent plus : quoi que le jeu ajoute ou retire, le nombre figé est remis en place.
- **Solde en banque** — jusqu'à **999 999 999 $**, déposé par le **propre système de transaction du jeu** : rien n'est écrit à la main en mémoire, donc l'argent est réel — il peut être dépensé, retiré au distributeur et versé à l'épargne famille, et le HUD comme le téléphone suivent d'eux-mêmes. Entrée complète le compte jusqu'au nombre affiché ; **le solde ne fait que monter ici** — l'écrire à la baisse à la main est exactement ce qui pousse le jeu à refuser les transactions bancaires jusqu'au rechargement, donc c'est le jeu lui-même qui le descend quand vous dépensez ou transférez. Le plafond de palier du compte grandit avec l'histoire, et le dépôt le respecte. (Si une ancienne version a écrit votre solde à la main, rechargez la sauvegarde une fois et le compte redevient sain.)

### NPC

- **Jouer en NPC** — prenez le contrôle de n'importe quel personnage du catalogue, Lucia et Jason compris.
- **Spawn de NPC** — faites apparaître des gens du catalogue dans le monde.
- **L'échange de corps bien fait** — quitter un corps le retransforme en passant ordinaire ; les sosies des protagonistes sont nettoyés au lieu d'errer dans le monde comme votre double.
- **Sauvegarder l'échange de corps** — restaurez en option votre corps échangé à la session suivante. Couper l'interrupteur efface immédiatement tout échange sauvegardé. Lucia et Jason eux-mêmes ne sont jamais sauvegardés — ce sont les protagonistes du jeu, pas de vrais échanges.
- **Gardes du corps** — spawn, gestion et renvoi des gardes.
- **Extras fun** — mode Grosse tête et plus.
- Portraits de NPC haute définition dans le catalogue.

### Armes

Un système complet de gestion des armes couvrant tout le catalogue du jeu, organisé en 14 catégories :

| Catégorie | Catégorie |
|---|---|
| Pistolets | Revolvers |
| PM | Fusils à pompe |
| Fusils d'assaut | Fusils tactiques |
| Snipers | Mitrailleuses |
| Lanceurs | Explosifs |
| Spécial | Corps à corps |
| Sports | Équipement |

- Les vrais noms d'armes du jeu.
- Images haute définition pour la plupart du catalogue.
- Les emplacements d'armes sont vidés avant l'attribution d'une nouvelle arme pour éviter les conflits lors du remplacement.
- Options de munitions.
- **Victimes en un coup** — tout ce que vous touchez meurt sur le coup : les dégâts poussés au-delà de toute réserve de vie, en plus du multiplicateur de dégâts plus mesuré.
- Options de dégâts des armes.
- **Tout donner / Tout recharger / Tout retirer** — l'arsenal en actions groupées : tout le catalogue accordé progressivement, les munitions rechargées sur tout ce que vous portez, ou l'inventaire vidé d'une pression.

### Véhicules

#### Spawn de véhicules

- Voitures
- Motos & vélos
- Bateaux
- Aéronefs
- Camions, fourgons & utilitaires
- Véhicules d'urgence
- Véhicules militaires

Les véhicules apparaissent à environ 4 mètres devant le joueur, au sol, pour les voitures, motos et deux-roues supportés. Les autres types gardent leur comportement de spawn natif.

- **Notes de performance** — sous l'aperçu du véhicule, les notes sur 10 de Vitesse / Accélération / Tenue de route / Freinage (issues des données [Palmshift](https://github.com/Piixell/Palmshift) réglées par la communauté), affichées uniquement pour les véhicules couverts — une note inconnue laisse simplement sa ligne de côté.
- **Special & Standout** — 282 configurations uniques d'histoire, de gangs et de missions en cinq catégories : le véhicule apparaît avec son kit spécial, ses pièces et sa livrée déjà montés.

#### Mods de véhicules

Tout pour votre bolide dans un sous-menu :

- **Voiture indestructible** — la protection tout-en-un : tant qu'elle est active, le véhicule est continuellement réparé (carrosserie, pièces), nettoyé (saleté, décalcomanies, humidité), gardé à pleine santé moteur/carrosserie/essence et remarqué invincible chaque seconde — il reste vraiment comme neuf sortie d'usine, et ça s'applique même à un véhicule que vous montez *après* l'avoir activée.
- **Retirer le tracker** — retire le tracker antivol de la voiture où vous êtes ou à côté : elle est à vous, à garder ou à vendre.
- **Débloquer la vitesse de pointe** — un simple ON/OFF : ON multiplie le plafond de vitesse par dix — sans limite en pratique — appliqué en continu, donc ça vous suit dans chaque nouveau véhicule ; OFF restaure le plafond du jeu en un passage.
- **Boost de vitesse** — multiplicateur d'accélération avec un vrai choix : Off / x1.5 / x2 / x3 / x5, indépendant du plafond de vitesse. Combinez comme vous voulez : punchy mais plafonné, ou fusée.
- **Nitro, Ceinture, Essence infinie, Pneus increvables**.
- **Pneus drift & niveau de drift** — comportement drift arcade avec une intensité réglable, pour les véhicules qui l'acceptent.
- **Amener le véhicule le plus proche** — le véhicule le plus proche dans un rayon de 60 m est déplacé devant vous, sur ses roues.
- **Portes ouvertes/fermées** — si une porte est ouverte tout se ferme, sinon tout s'ouvre — capot et coffre inclus.
- **Arracher les portes** — toutes les portes arrachées en une pression.
- **Puissance de freinage** — les freins mordent plus fort : Origine / x2 / x3 / Instantané, la décélération appliquée image par image.
- **Apesanteur, Pas de collision, Opacité, Biais de direction** — les toggles physiques : une voiture flottante, fantôme, transparente, ou qui tire d'un côté.
- **Monter dedans après le spawn** — après l'apparition du véhicule, vous êtes placé directement au volant.
- **Invoquer le dernier véhicule** — votre dernier véhicule conduit se téléporte devant vous, posé sur ses roues. **Monter dans le véhicule le plus proche** — directement au volant du plus proche dans un rayon de 100 m. **Niveau de saleté & Verrouillage des portes** — les contrôles d'entretien : à quel point la voiture paraît sale, et si ses portes restent verrouillées.

### Téléportation

Listes de coordonnées fournies, organisées par catégorie :

- Villes
- Cartes de collection
- Spots WAiNK Scan
- Véhicules uniques
- Magasins de Vice City
- Easter eggs

Options supplémentaires :

- **10 emplacements de positions sauvegardées** — sauvegardez, rechargez et renommez vos propres spots.
- **Annuler la dernière téléportation** — chaque téléportation mémorise votre position ; une pression vous y ramène.
- Téléportation vers le waypoint de la carte.
- Téléportation vers l'objectif de mission.
- Saut en avant.
- Suivi de progression de la collection, sauvegardé entre les sessions.

### Monde

- **ESP** — voyez les pions et véhicules à travers les murs, avec plusieurs modes et portées.
- **Nettoyer la zone** — retirez le trafic, les piétons ou tout autour de vous.
- Heure du jour et vitesse du monde.
- Contrôle de la météo.
- **Ralenti pendant que le menu est ouvert** — style roue des armes : le monde tourne à moitié ou quart de vitesse, ou s'arrête, pendant que vous naviguez (Inactif / Moitié / Quart / Arrêté).
- **Météo complète** — les 166 types de météo du jeu : les 33 principaux plus la liste classique, les variantes des quatre saisons et les météos de mission, chacune forcée comme le jeu la garde (plus de dérive au bout d'une minute). **Pluie, vent et neige se contrôlent indépendamment** du type — six niveaux de pluie, six vitesses de vent, cinq niveaux de neige jusqu'au blizzard — plus les **éclairs** à la demande, **Garder cette météo** (une mission qui impose son ciel est repoussée), le **gel** complet, et le **retour à la normale** qui rend le cycle au jeu.
- **Vitesse du monde jusqu'à x2 ou pause complète** — le temps du monde, de la tortue au double, ou arrêté net.
- Désactiver le trafic et les piétons.
- **Densités du trafic et des piétons, en curseurs** — des rues vides au double de la foule habituelle, en sept pas (Aucune / x0.25 / x0.5 / x0.75 / Normale / x1.5 / x2), au lieu du simple tout-ou-rien.
- **Figer le trafic / figer les piétons** — chaque véhicule (ou piéton) autour de vous est cloué sur place ; votre véhicule, ses passagers et vos gardes du corps ne sont jamais figés, et off libère tout.
- **Gravité réglable** — Normale, Basse, Très basse ou Nulle, pour tout le monde (la gravité lunaire reste un preset à part).
- **Niveau de la mer** — l'océan lui-même monté ou baissé en neuf pas, de -50 m sous la terre à +120 m au-dessus de la ville, restauré exactement à l'arrêt.
- Gravité lunaire.
- Révéler la carte.
- Options de monde supplémentaires.

### Atelier tuning

Dans `Véhicule → Atelier tuning` — le port de la recherche Kerosene, piloté par le composant mod du jeu (chaque appel interne vérifié octet par octet sur le build 1.0.2.1 et protégé contre les exceptions ; un mauvais build ferme l'atelier plutôt que de deviner).

- **Chaque slot du véhicule, chaque pièce que le jeu liste** — moteur, freins, boîte, suspension, carrosserie, roues, feux, plaques, équipement police et plus, chaque pièce par son vrai nom (23 298 pièces nommées depuis les fichiers du jeu), montée **en direct** avec gauche/droite comme le fait l'atelier : ce qui est là sort, la nouvelle entre, et la pose est vérifiée un instant après — une pièce que la native refuse est retentée par la routine d'ajout du jeu, donc les pièces d'autres kits passent aussi.
- **Full upgrade** — le plus haut Stage ou Level dans chaque slot performance, en une pression. Le look ne change pas.
- **Retour stock** — tout ce que l'atelier a changé sur le véhicule revient exactement comme c'était.
- **Peinture custom RGB en direct** — couleurs primaire et secondaire en curseurs rouge/vert/bleu, chaque changement matché instantanément sur la plus proche des ~4 000 peintures du jeu et posé ; **Restaurer** remet la peinture que le véhicule portait avant.

- **Versions d'usine** — versions police, taxi, coast guard, militaire, lifeguard et spéciales : le jeu les construit depuis des presets (une Lowline police est le modèle de base sur son kit police), et l'atelier les applique à la voiture où vous êtes — 3 344 presets d'usine sur 327 modèles, les versions de service nommées. Le rare preset qui laisserait la voiture sans carrosserie est surveillé et la carrosserie remise.
- **Pièces de ce véhicule** — chaque pièce des autres versions du modèle (rampe lumineuse, pare-buffle, livrées de service…) rejoint automatiquement la liste du slot, montée comme toute autre pièce.

### Spooner

Depuis le menu principal — le port de la création d'objets de Kyuhl (la recherche Spooner de Kerosene), piloté par les tâches de création async du jeu, exactement comme les peds et véhicules sont déjà créés ici :

- **4 760 objets par leurs noms**, dans les 19 catégories lues depuis une partie en cours sur ce build (meubles, caisses, travaux, lumières, panneaux, nourriture, outils…), chacun confirmé modèle valide. Une pression et l'objet tombe où vous regardez, au sol.
- **Ajustez ce que vous posez** — le dernier objet se déplace d'un quart de mètre par pression le long des axes du monde, tourne de quinze degrés, se fige sur place (plus rien ne le bouge, pas même vous en le traversant), se supprime ; **Tout enlever** supprime tout ce que le spooner a posé.

Leur spooner vole une caméra libre et drag à la souris ; celui-ci est à la manière du menu — les objets sont les mêmes, faits par les mêmes tâches de création, montrés et gardés de la même façon.

### Sandbox

Dans `Fun → Sandbox` — les jouets physiques, bâtis sur un même cœur : les piétons et véhicules autour de vous sont scannés sur les pools du jeu, et poussés avec l'impulsion native du jeu (scalée par la masse, donc le même chiffre déplace une personne et un camion).

- **Onde de choc** — une pression jette tout ce qui est dans les 15 m loin de vous.
- **Champ de force** — la même poussée, plusieurs fois par seconde, pour ce qui entre dans les 6 m.
- **Tremblement de terre** — dix secondes : la caméra tremble, les véhicules sautent et glissent, les gens sont secoués.
- **Inverseur de gravité** — ce qui vous entoure perd sa gravité et s'envole ; off la rend.
- **Voitures en gravité réduite** — les véhicules gardent un quart de leur gravité en poussée vers le bas : ils flottent sur les bosses au lieu de décoller.
- **Pluie de météorites** — des explosions en des points aléatoires autour de vous, jamais à moins de douze mètres.
- **Explosions en chaîne** — une épave fait sauter celles d'à côté.
- **Arme fun** — ce que vous tirez, au choix : figé sur place (retirez pour libérer), envolé quelques secondes, renversé (les gens se relèvent ensuite) — ou supprimé, sans retour possible.
- **Télékinésie** — ce que vous regardez flotte devant vous et suit votre visée ; une ligne le lance où vous regardez.
- **Tornade** — un entonnoir rôde autour de vous : ce qu'il attrape tourne, monte et est éjecté.
- **Trou noir** — un point devant vous aspire tout ; ce qui atteint le cœur disparaît.
- **Dash** — un petit bond dans la direction du regard, arrêté avant les murs.
- **Siège éjectable** — hors du véhicule, tout droit vers le haut.
- **Traînée de feu** — des feux derrière vous quand vous bougez.
- **Toucher incendiaire** — les gens que vous frôlez prennent feu.
- **Money Gun** : du cash tombe la ou vos tirs atterrissent — les props a butin qui paient quand on les ramasse. **Impact au sol** : en l'air a pied, tout droit vers le bas, et tout ce qui entoure l'atterrissage est projete, sans degats de chute.
- **Lance-pierre** : ce que vous tirez est lance dans votre direction de visee. **Teleportation** : un tir vous amene a ce qu'il touche, une fois par seconde.
- **Pluie de voitures / de pietons** : vehicules et gens tombent du ciel autour de vous — trente gardes chacun. **Mode zombie** : la moitie des gens autour se transforment, poings seulement. **Vehicle gun** : chaque tir tire un vehicule dans votre visee. **Stunts** : dash, grand saut et saut lateral — les kicks de Menyoo.

Les jouets ne démarrent pas tout seuls après un redémarrage (seul le mode d'arme choisi est mémorisé) — comme dans les autres menus, les destructeurs demandent un opt-in à chaque session.

### Emotes & Fortnite HUD

Dans `Fun → Emote Wheel & Fortnite HUD` — une suite d'emotes complète portée de [VI-Emotes](https://github.com/skicarver522/VI-Emotes), animée par un moteur de poses squelettiques natif :

- **Emote Wheel** — une roue radiale (maintenir View/Select sur manette, Z au clavier) : 115 emotes intégrées, prêtes à l'emploi.
- **Emotes Locker** — le navigateur : chaque emote avec son aperçu, les favoris à un clic.
- **Party Mode** — les PNJ proches dansent en sync avec vous ; rayon et nombre au choix.
- **Musique d'emote** — chaque emote a sa propre piste, intro et boucle.
- **Fortnite HUD** — la barre en surimpression, basculée à tout moment avec F7.
- **Full Emotes Pack** — un téléchargement optionnel dans le menu ajoute le pack communautaire (1 391 emotes) aux emotes intégrées.

### Panneaux en surimpression

Dans `Paramètres → Overlay` :

| Panneau | Description |
|---|---|
| **FPS** | Le vrai nombre d'images par seconde en jeu, plus le taux de génération d'images quand elle est active. |
| **Détails CptnTrainer** | Usage CPU, GPU et RAM, charge 3D et VRAM du GPU, informations console et build, état de l'upscaler, de la génération d'images et du ray-tracing, résolution de la fenêtre et coût de performance du panneau. |
| **Compteur de vitesse** | Une barre de vitesse réactive au volant. |
| **Logs** | Écrit `CptnTrainer.log` tant que c'est activé. |
| **Capture d'écran** | Capture la frame suivante en PNG, sans le menu du trainer. |

Le panneau Détails s'ajuste automatiquement à son contenu et est toujours rendu sous le menu principal.

Le menu du trainer et les panneaux sont exclus des méthodes de capture d'écran supportées.

### Injecteur

Un injecteur simple et honnête :

- Lit `CptnTrainer.dll` depuis son propre dossier, où qu'il soit — déplacez la paire où vous voulez, du moment qu'ils restent ensemble. La DLL à côté de l'injecteur est toujours celle qui est injectée.
- Emporte une copie de secours de la DLL en lui : si aucune DLL ne se trouve à côté, la copie embarquée est extraite à côté du log et utilisée — le jeu ne reçoit jamais silencieusement une copie périmée, le log dit exactement ce qui a été chargé.
- Sélectionnez le processus du jeu avec `↑ / ↓`, `Entrée` pour injecter.
- Seules les fenêtres d'application visibles sont listées ; les processus système et d'arrière-plan sont exclus.
- Protection contre la double injection — refuse d'injecter deux fois dans le même processus, ou dans un second processus alors qu'un autre fait déjà tourner le trainer.
- Codes d'erreur précis (`INJ-01` à `INJ-11`) écrits dans le log quand quelque chose échoue.
- Visionneuse de logs intégrée : `CptnTrainer-Injector.exe logs`.
- Supporte différents ports et loaders du jeu, dont FoxHound et Darner.
- Désinjection et réinjection sans redémarrer le jeu — la séquence d'arrêt est durcie : les threads de travail sont proprement joints, les hooks restaurés, et la DLL préfère rester chargée-mais-inerte plutôt que de se décharger sous du code en cours.

---

## Statut

> [!WARNING]
> Ce projet est un travail en cours. Certaines fonctionnalités sont expérimentales et peuvent changer entre les builds du jeu.

- Les fonctionnalités marquées **[WIP]** reposent sur des hypothèses sur l'interne du jeu. Elles peuvent n'avoir aucun effet ou, dans de rares cas, faire crasher le jeu.
- Les fonctionnalités connues pour crasher sont grisées, mais des soucis inattendus restent possibles.
- Certains panneaux peuvent afficher `-` quand le jeu n'expose pas l'information requise à un trainer injecté (par exemple la résolution de scène/sortie ou les compteurs GPU en direct).
- Les mises à jour du jeu peuvent casser des fonctionnalités existantes ou demander des correctifs de compatibilité.
- Le backend **Manette DualSens** vient d'arriver — si votre manette PlayStation reste muette dans ce mode, signalez-le (voir ci-dessous), rien n'aide plus que ça.

---

## Crédits

CptnTrainer s'appuie sur le travail de :

- **[SPIN0ZAi](https://github.com/SPIN0ZAi)** — les véhicules Special & Standout, les actions d'arsenal groupées, les contrôles d'invocation et d'entretien des véhicules, et toute la suite d'emotes : roue, locker, party mode et Fortnite HUD.
- **[VI-Emotes](https://github.com/skicarver522/VI-Emotes)** — le moteur d'emotes et le format de poses dont la suite est portée (MIT).
- **[Kerosene](https://github.com/ACDevkit/Kerosene)** — la recherche de l'atelier tuning et la création d'objets dont le Spooner est porté.
- **[Save Garage](https://github.com/NotHGM/save-garage) & [Astra XO](https://github.com/jazzbuzz/astraxo-gta6-save-editor)** — les données vérifiées des presets de véhicules spéciaux (GPL-3.0).
- **[Palmshift](https://github.com/Piixell/Palmshift)** — les notes de performance des véhicules ajustées par la communauté.

## Retours

Si quelque chose crash, fonctionne mal ou semble faux, [ouvrez une issue](../../issues) en décrivant :

- Ce que vous étiez en train de faire.
- Quelle fonctionnalité vous utilisiez.
- Ce que vous attendiez.
- Ce qui s'est réellement passé.

### Logs

Joindre votre fichier de log aide considérablement.

D'abord, activez les logs dans :

`Menu principal → Paramètres → Autres → Logs`

Puis attachez le fichier suivant à votre issue :

```text
%LOCALAPPDATA%\victory\CptnTrainer\CptnTrainer.log
```
- Sélection et injection du processus du jeu.
- Désinjection et réinjection du trainer.

Les retours et rapports de bugs aident à améliorer CptnTrainer et sa compatibilité avec les builds futurs du jeu.
