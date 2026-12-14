# CptnTrainer — notes de travail (agents)

## Build & déploiement — les pièges exacts

- **La DLL finale ne se build PAS avec `-p CptnTrainer-menu`** : ce flag ne produit que la lib.
  Il faut `cargo build --release` à la racine de `CptnTrainer-src/Trainer src` (crate `CptnTrainer-trainer`).
  Vérifier le résultat : `python3 -c "import io; d=io.open(r'...target\release\CptnTrainer.dll','rb').read(); print(len(d), b'<marqueur-de-la-version>' in d)"`.
  La taille correcte est ~42-45 MB (elle grossit avec les tables `.inc`).
- **L'injecteur embarque la DLL** : après chaque build de DLL, faire `touch build.rs` dans
  `CptnTrainer-src/DLL Injector` puis `cargo build --release`, sinon cargo ne ré-embarque pas la DLL fraîche.
- Déploiement byte-identique (vérifier par md5sum) :
  - `CptnTrainer.dll` racine + `E:\GTA 6\VODKA\mods\CptnTrainer.dll`
  - `CptnTrainer-Injector.exe` racine (copie de `DLL Injector/target/release/`)
- Version bumps : 3 Cargo.toml (`Trainer src/Cargo.toml`, `Trainer src/CptnTrainer-menu/Cargo.toml`, `DLL Injector/Cargo.toml`).
- **Jamais** de footer "Generated with Devin / Co-Authored-By" dans les commits (demande explicite).

## Vérifications obligatoires

- `cargo test -p CptnTrainer-menu --lib` — tout doit passer (129+ tests).
- `cargo check` sans **aucun** warning avant commit.
- Après toute édition de traduction : le test `lang::tests::every_translated_character_has_a_glyph`
  valide la couverture CJK ; le test turc exige une vraie traduction de tout ce qui est traduit en chinois.
- Les signatures de fonctions internes ont des tests `#[ignore]` contre le vrai binaire
  `E:\GTA 6\GTA6.Xbox.v1.0.2.1-CYBERLEEK\game_scarlett_master.exe` — les lancer explicitement si on touche vehmods/vehguard.

## Architecture (ce qui existe, ne pas réinventer)

- **Natives** : invoquées par hash dans les script-threads du jeu (`scriptthread::post(Want::…)`) — jamais sur le main thread.
- **Machine de création async** (peds/véhicules/objets) : pattern `SpawnState::Submitting/Polling` avec channels,
  token du task-type dans le script program, pin/unpin aux RVA fixes, status byte à +0x12 == 5, entité à +0x28/+0x30.
  Peds : `post_ped_spawn`. Objets : `post_object_spawn` (spooner). Timeout 300 frames, jamais d'attente.
- **Vecteurs ABI** : entrées packées x=lo32|y=hi32 cell0, z=lo32 cell1 ; sorties idem dans les cellules de résultat.
- **vehguard** : protection VEH (équivalent SEH) pour tout appel de fonction interne du jeu. Obligatoire.
- **Pages dynamiques** : pattern mods (`vehshop.rs`, `spooner.rs`) — `pages(first)`, ids namespacés,
  dispatch starts_with dans tree.rs, rebuild via DIRTY + app.rs. `tree::translate` traduit aussi les pages runtime.
- **Menu translations** : EN est la clé ; ne jamais utiliser de caractère hors glyphes (`font.rs` EXTRA + CJK).
  Le zh n'a pas : 雪/厂/库/漆/绿/初/象/品/删/租/涂/种/刻 (ni les saisons). Vérifier avec le test de glyphes.
- Font : glyphes rasterisés à la demande via GDI — ajouter des caractères à EXTRA est trivial
  (ä/ß/ã/õ manquent pour de/pt-BR ; le cyrillique passerait par des slots lazy façon CJK).

## État des releases

- 3.4.0 quick wins + météo complète (166 types) ; 3.5.0 densités/freeze/gravité/sea level + sandbox ;
  3.6.0 mod shop ; 3.6.1 presets usine (3 344) + pièces-du-véhicule ; 3.7.0 spooner (4 760 objets) ;
  3.7.1 money gun + ground slam ; 3.7.2 slingshot/teleport guns ;
  3.8.0 car/ped rain + zombie mode + vehicle gun + stunts (sandbox complet).
- REGLE CRITIQUE (bug 3.8.1) : tout nouvel item de menu doit avoir un bras de disponibilite,
  sinon il est GRISE « not yet » pour toujours. La chaine : tree.rs `CptnTrainer::available`
  (ids menu/go./settings.) → sinon Player::available → le match cote jeu `fn available(id)`
  dans game/actions.rs (~ligne 17843) → sinon NotYet = Err. Donc pour chaque nouvel id :
  l'ajouter au match cote jeu (style `game.ready(&[], true)` pour la machinerie propre au
  trainer) — y compris les prefixes dynamiques (`sbx.`, `spooner.`, `vshop.` couverts par
  starts_with). Verifier avec le script d'audit des ids (tree.rs x bras) avant chaque release.
- Fait en 3.8.0 : car/ped rain, zombie mode, vehicle gun (mode 8), stunts vehicule (dash/big/side jump).
- Machines de création : objets post_object_spawn (kind 0 spooner/1 cash), peds post_ped_spawn_at
  (exact=position exacte sinon ring doré ; kind 5 = rain), véhicules post_vehicle_spawn
  (kind 0 rain/1 gun+aim+speed). Toutes : token dans le script program, pin 0x0381A110,
  poll status byte q[0x12]==5, err q[0x20..0x28], entité q[0x28..0x38], timeout 300 frames.
  Véhicule : 14 cellules, layout vicehook exact (pos cellules 4-5, heading cellule 6, 0x10100
  cellule 7, 0xBF80000000000000 cellule 10, token cellule 13). CREATE_VEHICLE 0xE964952958DEF7B3,
  task type 0xB160382E3F59FF92. ROTATIONS EN RADIANS sur ce build.
- Reste à faire (non commencé) :
  * Wheels & Tires — EXP même chez Kerosene (« quels slots chaque voiture liste, pas vu en jeu ») :
    recherche in-game nécessaire avant tout port, tables wheel_*/tyre* du jeu. NE PAS promettre.
  * Spooner avancé : freecam de placement, drag souris, attach, copy, recherche dans le browser,
    spawn de véhicules/peds. La caméra existe (sbx_cam) ; le drag est un projet UX complet.
    Amélioration vehicle gun possible : magazine de véhicules pré-spawnés (kerosene sandbox.cpp ~329-420).
  * Langues de/pt-BR : glyphes ajoutables à font.rs EXTRA (ä ß ã õ manquent, rasterisation GDI
    à la demande) ; le volume est la traduction des ~665 chaînes × 2. Russe = slots lazy type CJK.
    Arabe = projet de rendu séparé (RTL+shaping).
- Références : kerosene/src/sandbox.cpp, spawn.cpp (vspawn cellules), chiev-vi trainer.hpp.
- Référence recherche : Kerosene dans `C:\Users\kinde\AppData\Local\Temp\kerosene` (peut être effacé — re-extraire si besoin).

## 3.4.1 — lecons de l'audit stabilite (2026-12-15)

- Le crash spooner venait des coordonnees de creation jamais validees : `valid_pos` garde les trois machines (objet/vehicule/ped) — NaN ou hors-monde = drop + log, jamais transmis au moteur.
- Fire trail : cap 30, 8 s de vie, extinction STOP_FIRE_IN_RANGE a l'expiration et a l'uninject — les feux sans bookkeeping epuisent les pools du moteur.
- Ne jamais DELETE_ENTITY sans DOES_ENTITY_EXIST d'abord (le monde nettoie de son cote).
- vehguard : slots indexes par profondeur (appels imbriques) + uninstall obligatoire dans le chemin de decharge — un handler VEH laisse en place apres unload est un pointeur pendant.
- TIME_MODE : le runtime vodka/larp deplace les blocs de code — le scan flexible en fenetre +-64K autour du RVA de reference suit le reader si les octets correspondent ailleurs.
- Test `availability_coverage` (tests/) : parse tree.rs + les trois niveaux de dispatch — toute nouvelle ligne de menu sans bras de disponibilite fait echouer la suite. NE JAMAIS merger un item sans ce test vert.
- Deploiement : dossier release (DLL a cote de l'injecteur — elle gagne par design) + VODKA/mods/CptnTrainer.dll. Larp n'a pas de mods/ connu : l'injecteur est le chemin. L'injecteur affiche l'empreinte FNV de la DLL chargee.
