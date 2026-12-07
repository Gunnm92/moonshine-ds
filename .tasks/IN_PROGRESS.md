# In Progress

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
