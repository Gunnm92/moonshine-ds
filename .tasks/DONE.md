# Done

## TASK-012: Wine en Wayland natif sous ferriscope : couleurs criardes et HDR jamais activé
**Priority:** P3 | **Tags:** ferriscope, wayland, hdr, couleurs
**Updated:** 2026-12-07 18:24

Constaté le 07/12 dans SteamBox (ds5.5, ferriscope 0.5.1, appli « Steam Big Picture », session HDR, NVIDIA 620), sur FC 27 (proton-cachyos 11 via wsquashfs-launcher/umu), en changeant une seule variable à la fois dans l'autorun :

| Mode | HDR (Moonshine) | Couleurs |
|---|---|---|
| Wayland natif (`PROTON_ENABLE_WAYLAND=1`), `DXVK_HDR=1` | jamais de `Content switched to HDR` | criardes |
| Wayland natif, `DXVK_HDR=0` | — | criardes |
| X11 (`winex11.drv`), `DXVK_HDR=0` | — | normales |
| X11, `DXVK_HDR=1` | HDR (scRGB → BT.2020/PQ) | normales |

Plus de crash en Wayland natif (TASK-010). Ni le jeu, ni le HDR, ni OptiScaler (injecté dans tous les cas via `_defaults.autorun`) ne sont en cause.

**Pistes :**
- `colour_management.rs` ne convertit rien pour une surface SDR : plutôt un format de swapchain encodé deux fois en sRGB, entre la couche WSI de ferriscope (qui présente toute swapchain au pilote en sRGB-nonlinear) et le WSI Wayland NVIDIA ;
- HDR : vérifier si la couche WSI rapporte l'espace de couleurs (`swapchain_feedback`) pour une surface Wayland native, et quelle description `wp_color_management` l'emporte (pilote ou Wine) ;
- journaux `MOONSHINE_LOG=info,ferriscope=debug` pendant une partie en Wayland natif (coupe la session) ;
- essayer un autre jeu en Wayland natif pour savoir si c'est général ;
- signaler à hgaiser/ferriscope avec ces éléments.

Contournement : rester en X11 (défaut de l'appli « Steam Big Picture », `winewayland.drv=d`).

### Plan

Corrigé et publié le 07/12 dans `v0.22.0-ds5.6`. Cause : Wine en Wayland natif crée sa swapchain en `R16G16B16A16_SFLOAT` / `PASS_THROUGH_EXT` et décrit la surface lui-même ; la couche WSI ferriscope forçait `SRGB_NONLINEAR`, et le WSI Wayland NVIDIA décrivait la surface en sRGB par-dessus Wine. Correctif `driver_colour_space()` (garde le pass-through sur une surface Wayland native), PR amont https://github.com/hgaiser/ferriscope/pull/7, appliqué en attendant par `dist/install-wsi.sh` depuis `dist/ferriscope-patches/`. Validé en direct sur FC 27 (couleurs normales, HDR). SteamBox passe les jeux Steam en Wayland natif par défaut (SteamBox 62a1b77). À suivre : la PR ; retirer le patch quand une release de ferriscope l'inclut.

---
## TASK-010: ferriscope : erreur de protocole wp_color_manager_v1 qui tue les jeux Wine en Wayland natif
**Priority:** P2 | **Tags:** ferriscope, wayland, bug, hdr, couleurs
**Updated:** 2026-12-07 18:09

Constaté le 07/12 dans SteamBox (appli « Steam Big Picture », session HDR, ferriscope v0.4.0 avec moonshine v0.21.0-ds5.4). FC 27 sous proton-cachyos 11 avec `PROTON_ENABLE_WAYLAND=1` démarre en Wayland natif, puis Wine est tué au bout d'environ 10 s :

```
err:waylanddrv:waylanddrv_unix_read_events Protocol error on wp_color_manager_v1#81 with code 1
err:waylanddrv:wayland_read_events_thread Failed to read events from the compositor, terminating process
```

**Corrigé en amont (07/12) :** ferriscope v0.5.1 (commit 6fc3c4c, ticket https://github.com/hgaiser/ferriscope/issues/6 fermé), repris par Moonshine v0.22.0 et donc par la v0.22.0-ds5.5. Cause confirmée : le WSI du pilote Vulkan (swapchain SDR) et Wine (swapchain HDR) créent chacun un `wp_color_management_surface_v1` sur la même surface ; ferriscope en accepte maintenant un par liaison du gestionnaire. Un autre utilisateur confirme sur le ticket que ça marche.

**Reste :** vérifier FC 27 en Wayland natif et en HDR une fois la ds5.5 dans SteamBox (couche WSI 0.5.1 avec le binaire).

**Débloque :** SteamBox TASK-001.

### Plan

Validé le 07/12 avec la ds5.5 (ferriscope 0.5.1) : FC 27 en Wayland natif (`PROTON_ENABLE_WAYLAND=1`, `winewayland.drv` chargé) tient 2 puis 8 min sans erreur `wp_color_manager_v1` (avant : tué à ~10 s). Crash corrigé. En Wayland natif, les couleurs sont criardes et le HDR ne s'active pas : suivi à part (TASK-012). Autorun de FC 27 remis d'origine.

---
## TASK-011: Fusionner Moonshine v0.22.0 (ferriscope 0.5.1, overlay de performances)
**Priority:** P3 | **Tags:** release, amont, ferriscope
**Updated:** 2026-12-07 17:29

À faire dès que hgaiser/moonshine publie la version qui suit la v0.21.0 (sa branche principale utilise déjà ferriscope 0.5.0 depuis le 05/12) : fusionner dans la branche `dualsense` et publier une ds5.5.

**Ce qu'apporte ferriscope 0.5.0 :** l'overlay de performances de Steam. Avec `--mangoapp` (`CompositorConfig::mangoapp`, demande `steam` et `xwayland`), ferriscope lance `mangoapp`, et le réglage « Overlay de performances » du menu d'accès rapide fonctionne. `mangoapp_dir` donne le dossier du fichier de config que Steam réécrit : l'appli hébergée doit le voir au même chemin.

**À prévoir côté SteamBox :**
- `mangoapp` (paquet mangohud) dans l'image ;
- l'option côté Moonshine (voir comment l'amont l'expose dans `config.toml`) ;
- la couche WSI (`libferriscope_wsi.so`) et le binaire doivent rester de la même version : installer depuis l'archive de la release.

**Ne corrige pas** ferriscope#6 (HDR et Wayland natif, voir TASK-010) : `colour_management.rs` est inchangé en 0.5.0. Vérifier à la fusion si une version plus récente le corrige.

Pièges de fusion connus : `cargo build --locked` échoue après une fusion amont (relancer sans `--locked`, puis committer Cargo.lock) ; upload gh en 408 → passer par curl (voir mémoire project-moonshine-steambox).

### Plan

Release `v0.22.0-ds5.5` publiée le 07/12 (tag sur d9caa4e, archive envoyée par curl). Fusion de l'amont v0.22.0 (ferriscope 0.5.1, overlay mangoapp, page play), conflit `src/session/mod.rs` résolu. Inclut TASK-003 et TASK-008 (index du micro), validées en direct. Binaire et WSI installés à la main dans le conteneur SteamBox (anciens en `.ds54`) : à remplacer par l'image au prochain `make push`. Reste côté SteamBox : `mangoapp` dans l'image ; TASK-010 à vérifier en jeu.

---
## TASK-008: Steam n'affiche que « Moonshine microphone » dans ses sorties audio
**Priority:** P2 | **Tags:** audio, steam, bug
**Updated:** 2026-12-07 17:27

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

Corrigé le 07/12 (commit 69d2d9c, ds5.5) : le micro et la sortie principale avaient tous deux l'index Pulse 1 ; Steam, qui suppose la numérotation unique de PipeWire, les rangeait sous le même id (1048577) et le micro écrasait la sortie. Le micro passe à l'index 2 (`SINK_INDEX`/`SOURCE_INDEX`, test `sinks_and_the_microphone_have_distinct_indices`). Validé en direct : Steam voit 1048577 (sortie), 1048578 (micro), 1048592 (DualSense) ; la sortie « moonshine » apparaît en 5.1 ou 7.1 selon l'option. Bug aussi dans l'amont (8e3d0e7) : à proposer à hgaiser/moonshine.

---
## TASK-003: Avertissement « Sleep inhibit » à chaque démarrage
**Priority:** P4 | **Tags:** bug
**Updated:** 2026-12-07 17:18

Mineur. L'avertissement « Sleep inhibit » (`ServiceUnknown` sur `org.freedesktop.login1`, avec le conseil « groupe moonshine ») revient à chaque démarrage. `check_inhibit` (`src/healthcheck.rs`) interroge logind sans regarder `inhibit_sleep = false`. Or il n'y a pas de logind dans l'image SteamBox, exprès. Sans effet sur le streaming.

**Correctif :** ne lancer ce contrôle que si `inhibit_sleep` vaut `true`, à mettre dans la prochaine release.

### Plan

Fait le 07/12 dans la ds5.5 (commit 2daba44) : `run_healthcheck` n'appelle `check_inhibit` que si la config est absente ou si `inhibit_sleep = true`.

---
## TASK-007: v0.21.0-ds5.4 à valider dans SteamBox
**Priority:** P1 | **Tags:** validation, release
**Updated:** 2026-12-07 00:04

Release du 04/12 : fusion de Moonshine v0.21.0 (pyrowave dans le navigateur, ferriscope v0.4.0, scanner Epic). Tests unitaires OK, pas encore essayée en direct.

Après le prochain `make push` de SteamBox, vérifier stream Moonlight, son et DualSense. Binaire ds5.3 gardé dans `target-out/` pour revenir en arrière.

Détails, mesures et pièges Docker : `docs/plan.md`.

### Plan

Validée en direct le 07/12 dans SteamBox : stream Moonlight, son 5.1 et DualSense sans souci particulier. Restent à part : la liste des sorties dans Steam (TASK-008, pareil en ds5.3) et ferriscope (TASK-010/011). Attention : `target-out/moonshine` n'est pas la ds5.3, il faut prendre l'archive de la release pour revenir en arrière.

---
