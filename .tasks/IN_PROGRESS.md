# In Progress

## TASK-008: Steam n'affiche que « Moonshine microphone » dans ses sorties audio
**Priority:** P2 | **Tags:** audio, steam, bug
**Updated:** 2026-12-07 17:23

Constaté le 06/12 dans SteamBox (appli « Steam Big Picture »). Dans les paramètres son de Steam, la liste des sorties ne propose que « Moonshine microphone ». La sortie 5.1 « Moonshine virtual output » (`moonshine`) n'y figure pas. L'utilisateur l'y voyait auparavant avec Moonshine.

**Ce qui marche quand même :** le son. Les jeux sortent sur la sortie par défaut `moonshine`. La chaîne 5.1 a été vérifiée de bout en bout le 06/12, canal par canal, jusqu'à la HDMI d'aibox.

**Déjà écarté :**
- la ds5.4 : même résultat en ds5.3, archive de la release remise en place pour le test. La réponse NoEntity à `SendObjectMessage` (commit amont f28297e) n'est donc pas en cause ;
- aibox (client) : la liste vient du serveur Pulse de Moonshine, que Steam voit seul depuis le runtime privé du bac à sable.

**Pistes :**
- journaliser en debug les commandes Pulse que Steam envoie à l'ouverture des paramètres son (`GetSinkInfoList`, `GetCardInfoList`, `SendObjectMessage` et leurs chemins, `Subscribe`) ;
- comparer les propriétés de la sortie virtuelle (`new_dummy` : pas de `device.class`, `device.api`, ni de carte) avec celles de la sortie DualSense, plus complètes ;
- Steam lit-il les cartes (`GetCardInfoList`) plutôt que les sorties ? Moonshine n'en annonce peut-être aucune ;
- `systemaudiomanager.txt` de Steam indique toujours le gestionnaire « default » ;
- retrouver quand l'affichage marchait : avant le runtime privé de la ds5.3, Steam voyait le PipeWire du conteneur.

### Plan

- Cause probable trouvée le 07/12 : le micro (`SOURCE_INDEX = 1`) et la sortie principale (`new_dummy(1)`) ont le même index Pulse. PipeWire donne un index unique à chaque objet, et Steam (gestionnaire « default », `steamui_audio.txt` : `SinkAdded: 1048577` = 0x100000|1) range sorties et sources par index : le micro écrase la sortie. Avant la ds5.3, Steam voyait le PipeWire du conteneur, d'où « ça marchait avant ».
- Correctif (`src/session/stream/audio/pulse_server/mod.rs`, commit après 2b6a9ad) : `SINK_INDEX = 1`, `SOURCE_INDEX = 2`, test `sinks_and_the_microphone_have_distinct_indices`. Bug aussi présent dans l'amont (commit 8e3d0e7) : à proposer à hgaiser/moonshine une fois validé.
- Reste : vérifier en direct que Steam liste « Moonshine virtual output » (et la sortie DualSense, 1048592).

---
## TASK-011: Fusionner Moonshine v0.22.0 (ferriscope 0.5.1, overlay de performances)
**Priority:** P3 | **Tags:** release, amont, ferriscope
**Updated:** 2026-12-07 17:18

À faire dès que hgaiser/moonshine publie la version qui suit la v0.21.0 (sa branche principale utilise déjà ferriscope 0.5.0 depuis le 05/12) : fusionner dans la branche `dualsense` et publier une ds5.5.

**Ce qu'apporte ferriscope 0.5.0 :** l'overlay de performances de Steam. Avec `--mangoapp` (`CompositorConfig::mangoapp`, demande `steam` et `xwayland`), ferriscope lance `mangoapp`, et le réglage « Overlay de performances » du menu d'accès rapide fonctionne. `mangoapp_dir` donne le dossier du fichier de config que Steam réécrit : l'appli hébergée doit le voir au même chemin.

**À prévoir côté SteamBox :**
- `mangoapp` (paquet mangohud) dans l'image ;
- l'option côté Moonshine (voir comment l'amont l'expose dans `config.toml`) ;
- la couche WSI (`libferriscope_wsi.so`) et le binaire doivent rester de la même version : installer depuis l'archive de la release.

**Ne corrige pas** ferriscope#6 (HDR et Wayland natif, voir TASK-010) : `colour_management.rs` est inchangé en 0.5.0. Vérifier à la fusion si une version plus récente le corrige.

Pièges de fusion connus : `cargo build --locked` échoue après une fusion amont (relancer sans `--locked`, puis committer Cargo.lock) ; upload gh en 408 → passer par curl (voir mémoire project-moonshine-steambox).

### Plan

- [x] Tag `v0.22.0` fusionné (80e8e4c), conflit `src/session/mod.rs` résolu (shared_dir + sortie DualSense).
- [x] TASK-003 incluse ; commit de release 2daba44 (Cargo.lock, note dans `docs/plan.md`).
- [x] Compilation Arch OK ; tests UI 16/16, lib 294/295 (échec connu en root) ; WSI 0.5.1 ; binaire et WSI dans `target-out/ds5.5/` (moonshine sha256 b1397360…).
- [x] mangoapp : actif tout seul avec `steam_integration`, aucune option ; config dans `$XDG_RUNTIME_DIR/<session>`, déjà monté dans le runtime privé. SteamBox : ajouter mangohud/mangoapp à l'image.
- [ ] Pousser `dualsense`, publier la release `v0.22.0-ds5.5` (archive usr/ : binaire, WSI, README ; upload par curl).

---
