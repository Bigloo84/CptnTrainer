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
  3.7.1 money gun + ground slam ; 3.7.2 slingshot/teleport guns.
- Reste à faire : vehicle gun (magazine de véhicules pré-spawnés — gros morceau), car/ped rain
  (adapter post_ped_spawn : positions paramétrables au lieu du ring doré), zombie mode (risque IA),
  variantes de saut, spooner freecam/drag, wheels (EXP), langues de/pt-BR/ru.
  Références : kerosene/src/sandbox.cpp (vehicle gun magazine lignes ~180-420, rain ~424+, zombie),
  chiev-vi/samples/trainer/trainer.hpp (slingshot case 3, teleport case 4 — faits).
- La machine objets (post_object_spawn) a un tag kind : 0 spooner → SPOONED_OBJECTS, 1 cash → MONEY_CASH.
  post_ped_spawn est spécialisé ring doré + sonde sol — à paramétrer pour car/ped rain.
- Référence recherche : Kerosene dans `C:\Users\kinde\AppData\Local\Temp\kerosene` (peut être effacé — re-extraire si besoin).
