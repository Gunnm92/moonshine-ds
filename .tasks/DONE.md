# Done

## TASK-017: Proposer le support DualSense en amont (hgaiser/moonshine)
**Priority:** P3 | **Tags:** dualsense, upstream
**Updated:** 2026-12-29 10:09

Découpage en étapes 0 à 5, sources et points bloquants : `docs/plan.md`, section « Proposer la DualSense en amont ».

Ouvert le 20/12 : demande hgaiser/moonshine#324 (étape 0), PR #325 (étape 1, `CONFIG_PROC_CHILDREN`) et #326 (étape 2, index du micro), rattachées à #324.

### Plan

- Terminé : la DualSense USB est dans le `main` de hgaiser (#347, fusionnée le 2026-12-28), et la demande #324 est fermée.
- Fusionnées : #325, #337 à #340, #342 (haptiques en 1 ms), #347. Fermées sans fusion : #323 et #326, remplacées par le PipeWire privé par session (#328).
- Essais restants : TASK-023.

---
## TASK-022: Tester les haptiques DualSense du main amont (653e84b)
**Priority:** P2 | **Tags:** dualsense, upstream
**Updated:** 2026-12-29 10:09

hgaiser a ajouté sa version des haptiques DualSense (8a1ba32) : manette uhid Bluetooth et carte son 4 canaux PipeWire, sans `sysfs.path` ni parent USB. Vérifier quels jeux la font marcher (God of War, RIDE 6, F1 22 ; GE-Proton et proton-cachyos) avant de répondre sur hgaiser/moonshine#324.

moonlight-qt ds5.7 annonce déjà `LI_CCAP_HAPTICS_PCM` (0x8000) et lit `0x5601` : pas de changement client pour les haptiques. Le haut-parleur (`0x5533`/`0x5535`) n'est pas lu.

### Plan

- Essais du 23/12 avec God of War Ragnarök, manette Bluetooth de l'amont (653e84b) : reconnue sous GE-Proton 11-19, flux 4 canaux presque muet ; pas reconnue sous proton-cachyos 11.0-20261204. Correction du 27/12 : ce jeu la voit aussi sous proton-cachyos si `libScePad.dll` de Sony est là où il la cherche.
- Cause de l'écart : GE-Proton présente la DualSense Bluetooth comme USB (`PROTON_DUALSENSE_BT_AS_USB`), pas proton-cachyos.
- Réponse publiée sur #324, puis manette USB fusionnée (#347). Les essais facultatifs restants (RIDE 6, F1 25) rejoignent TASK-023.

---
## TASK-026: Proposer la DualSense USB en option à hgaiser
**Priority:** P2 | **Tags:** dualsense, upstream
**Updated:** 2026-12-29 10:09

Mettre `dualsense-pipewire` à jour sur le `main` amont (5b05702), avec le seul commit de la DualSense USB, et préparer la PR (#324). Aucune publication sans accord de l'utilisateur sur le texte.

### Plan

- **Fusionnée le 2026-12-28 : hgaiser/moonshine#347** (5683393 dans son `main`, pas encore dans une version publiée ; dernière : 0.24.0). hgaiser y a joué plusieurs heures avec une vraie DualSense, haptiques comprises.
- Version fusionnée : manette USB par défaut (`dualsense = "usb"`), mais seulement pour un client qui annonce les haptiques HD (`0x8000`) ; les autres reçoivent la DualSense Bluetooth. Le code USB est dans Moonshine, la crate `ds5-usbip` n'est pas reprise.
- Correction de la note du 27/12 (« la manette vibre normalement » sur Mac) : les essais suivants ont montré qu'avec la manette USB et un client sans haptiques HD, God of War ne vibre pas. D'où la règle ci-dessus. Avec GE-Proton, il faut en plus `PROTON_DUALSENSE_BT_AS_USB=0` (documenté dans `TIPS.md`).
- La version finale n'a pas été essayée en jeu chez nous : suivi dans TASK-023.
- DELOS par le VPN : ticket DELOS-STREAM/DELOS-apple#117, ouvert ; suivi dans TASK-023.

---
## TASK-025: Proposer à hgaiser les correctifs pour le fonctionnement en Docker
**Priority:** P2 | **Tags:** upstream, conteneur
**Updated:** 2026-12-23 19:03

Quatre correctifs de `dualsense-pipewire` (TASK-024) sont utiles à tout Moonshine en conteneur, sans rapport avec la DualSense : `/dev/uinput` sans CUSE (b0d4fee), bus de `DBUS_SESSION_BUS_ADDRESS` (fb7055f), contrôle d'inhibition (83c2c71), arrêt avec le panneau ouvert (7c77744).

### Plan

- Quatre PR ouvertes et **fusionnées par hgaiser** le 23/12 :
  - hgaiser/moonshine#337 (arrêt avec le panneau ouvert), #338 (bus de session), #339 (inhibition de veille) : telles quelles ;
  - #340 (`/dev/uinput` sans CUSE) : avec son commit c46f132, seulement quand `/dev/cuse` n'existe pas, et seulement pour les manettes virtuelles (pas les claviers ou souris virtuels).
- Contexte amont : Dockerfile refusé (#88), périphériques gérés par l'hôte refusés (#330). Des correctifs généraux et petits passent bien.
- `dualsense-pipewire` : à la prochaine reprise du `main` amont, retirer ces quatre commits et garder la version de hgaiser pour `/dev/uinput`.

---
## TASK-024: dualsense-pipewire : reprendre le main amont et les correctifs de conteneur
**Priority:** P2 | **Tags:** dualsense, upstream, conteneur
**Updated:** 2026-12-23 18:25

Mettre `dualsense-pipewire` à jour sur `upstream/main` (b0cda28 : #319 inotify, noms d'appareils uniques, règle libinput), puis reporter du fork ce qui manque encore pour tourner dans SteamBox.

### Plan

- `dualsense-pipewire` rebasée sur `upstream/main` b0cda28, 6 commits, poussée sur `origin` (7c77744). Ancienne branche : étiquette locale `sauvegarde-dualsense-pipewire-20261223`.
- Manette USB enregistrée avant l'attache (`LocalAttachment::attach_with`), car `announce_nodes` n'existe plus en amont. Haptiques toujours en 1 ms, code inchangé.
- Conteneur : vrai `/dev/uinput` sans CUSE, bus de `DBUS_SESSION_BUS_ADDRESS`, pas de contrôle d'inhibition si `inhibit_sleep = false`, arrêt avec le panneau ouvert. Le reste était déjà en amont. TouchSlots du fork non reporté (hors conteneur).
- Tests, clippy et doc OK. Installée dans SteamBox le 23/12 (binaire 8f86790a) ; sauvegardes `/config/.config/moonshine-sauvegarde-20261223-essai1` (essai précédent) et `/config/.config/moonshine-sauvegarde-20261223` (ds5.11).
- Validé en réel (GoW, GE-Proton 11-19, Mac) : manette reconnue, retour après coupure en pleine partie, deux redémarrages depuis le panneau (arrêt en 0,2 s, prêt en moins de 3 s).
- Haptiques en jeu avec un client `0x8000` : suivi dans TASK-023.

---
## TASK-021: Vibrations HD perdues après 65 536 paquets (FC 27, 1 à 2 minutes)
**Priority:** P1
**Updated:** 2026-12-20 13:31

Les paquets 0x5601/0x5602 partent en `UnreliableSequenced` sur le canal 8, numérotés sur 16 bits. Aucun paquet fiable ne passe sur ce canal, donc le numéro n'est jamais remis à zéro : après 65 535, l'ENet C du client jette tout (`seq <= incomingUnreliableSequenceNumber`) jusqu'à la fin de la session. Mesuré en direct sur FC 27 : environ 700 paquets/s, soit 94 s.

### Plan

Fait le 20/12, publié en `v0.22.0-ds5.11` :
- `control/mod.rs` : paquets 0x5601/0x5602 envoyés en `Unsequenced` (`audio_packet`) ; le client les ordonne par leur numéro sur 32 bits.
- Reproduit avec l'ENet de moonlight-common-c : 65 535 reçus sur 200 004 avant, tous après.
- Essai réel sur FC 27 validé par l'utilisateur.

---
## TASK-020: Adapter la DualSense USB aux manettes uhid de l'amont (virtual_pad)
**Priority:** P2
**Updated:** 2026-12-20 12:30

Reprendre f803a21 (hgaiser : inputtino remplacé par des manettes uhid, module `virtual_pad`) dans une branche à part, `virtual-pad`, issue de `dualsense`. La DualSense USB (ds5-usbip) doit rester disponible à côté des manettes uhid. Pas de PR ni de release avant accord. Prépare l'étape 3 de hgaiser/moonshine#324.

### Plan

Fait le 20/12, publié en `v0.22.0-ds5.10` :
- f803a21 fusionné ; DualSense USB isolée dans `input/usbip_pad.rs`, même interface que `VirtualPad`, repli sur uhid conservé.
- File de retours non bloquante (plus vibrations des gâchettes Xbox) et suivi des doigts du pavé tactile gardés ; inputtino retiré.
- `moonshine-pad-test --kind dualsense-usb` pour essayer sans client.
- Vérifié : clippy, fmt, tests, comparaison uhid/USB dans SteamBox, puis essai réel par l'utilisateur.

---
## TASK-019: Corriger les 8 points de clippy du code DualSense
**Priority:** P3 | **Tags:** dualsense, upstream
**Updated:** 2026-12-20 11:08

`cargo clippy --workspace --all-targets --all-features -- -D warnings` (toolchain Arch du 20/12) signale 8 points dans `pulse_server/commands.rs`, `pulse_server/mod.rs` et `dualsense_audio.rs`. À corriger sans changer le comportement, avant de proposer ce code en amont (TASK-017).

### Plan

- 7 points corrigés dans le code (`commands.rs`, `mod.rs`, `dualsense_audio.rs`), comportement inchangé.
- `PulseServer::spawn` (8 arguments) : `#[allow(clippy::too_many_arguments)]`, comme ailleurs en amont.
- clippy sans erreur sur tout le workspace ; tests 299/300 (échec connu en root), ds5-usbip 83/83, interface 16/16.

---
## TASK-018: ferriscope 0.6.0 : correctif WSI repris par l'amont
**Priority:** P2 | **Tags:** ferriscope, upstream
**Updated:** 2026-12-20 10:50

La PR hgaiser/ferriscope#7 (pass-through gardé en Wayland natif) est fusionnée et publiée dans ferriscope v0.6.0 (20/12). Passer à cette version et retirer notre correctif local (`dist/ferriscope-patches`, ajout dans `dist/install-wsi.sh`).

### Plan

- ferriscope 0.6.0 (commit 4a24657) ; correctif WSI identique repris par l'amont, `dist/ferriscope-patches` retiré.
- `PenEvent::rotation` à `None` : Moonlight n'envoie que la direction de l'inclinaison.
- v0.22.0-ds5.9 publiée et installée dans SteamBox (binaire c3a66959…, couche ff06524b…) ; retour possible : `moonshine.ds58` et `libferriscope_wsi.so.ds56`.
- Tests 299/300 (échec connu en root). Essai réel en session (HDR en Wayland natif) à faire par l'utilisateur.
- Clippy (toolchain récente) : 8 points de style dans l'ancien code DualSense, à corriger avant de le proposer en amont.

---
## TASK-016: Serveur Pulse : boucle sans fin quand un client ferme pendant une lecture (son figé, arrêt de Moonshine)
**Priority:** P1 | **Tags:** audio, bug, amont
**Updated:** 2026-12-20 09:43

Constaté le 20/12 à 10:17 dans SteamBox : « Session shutdown timed out after 10s — triggering application shutdown », Moonshine s'arrête et s6 le relance, la nouvelle session est coupée.

Cause très probable : dans `PulseServer::recv`, une lecture de 0 octet (client parti) n'est pas traitée et la boucle repart sans fin. Le fil audio ne rend plus la main, l'encodeur attend ses trames et garde son jeton d'arrêt. Défaut présent en amont (v0.22.0). Reproduit avec des clients bruts : son bloqué dès le 9e.

### Plan

- pulse_server/mod.rs : une lecture de 0 octet ferme le client au lieu de boucler.
- Test clients_that_close_during_a_read_do_not_hang_the_server : échoue sans la correction, passe avec. 299 tests sur 300, seul échec connu en root.
- Commit 8186561, release v0.22.0-ds5.8 (binaire 684ef12c…, sans la sonde de TASK-013), installée dans SteamBox le 20/12 à 10:31 ; ancien binaire avec sonde : /usr/bin/moonshine.vlc015.
- Proposé en amont : hgaiser/moonshine#323 (branche fix/pulse-client-eof), peut-être la cause de l'issue #308.

---
## TASK-015: Serveur Pulse : flux créés par l'API étendue refusés (VLC, vidéos d'EmulationStation muettes)
**Priority:** P1 | **Tags:** audio, bug
**Updated:** 2026-12-20 09:12

Constaté le 20/12 dans SteamBox : les vidéos d'aperçu d'EmulationStation (libVLC, greffon pulse) n'ont pas de son ; VLC journalise « stream connection failure: Protocol error ». pacat et Wine passent.

Cause : avec pa_stream_new_extended, sample_spec et channel_map sont vides, tout est dans `formats`. CreatePlaybackStream reprend le format de là mais renvoie le channel_map vide (0 canal) : libpulse refuse la réponse (ss.channels != cm.channels).

### Plan

Fait le 20/12, validé dans SteamBox par Moonlight (son des vidéos d'EmulationStation) :
- commands.rs : channel_map lu dans le format de l'API étendue (repli sur l'ordre usuel) ; max_length par défaut 200 ms → 2 s, cible toujours plafonnée à 200 ms (VLC écrit ~1 s d'avance).
- Commit 6464e30, release v0.22.0-ds5.7 publiée (binaire 5e2b0b1e…, sans la sonde de TASK-013, couche WSI de ds5.6). 298 tests sur 299, seul échec : delete_removes_read_only_folders, connu en root.
- SteamBox prend la dernière release au prochain build (MOONSHINE_DS_TAG vide). En attendant, le conteneur garde le binaire 970f2e18… avec la sonde.

---
## TASK-005: Haut-parleur de la DualSense dans Longshot
**Priority:** P3 | **Tags:** dualsense, audio, amont
**Updated:** 2026-12-07 19:26

Non géré sous Linux (`hos_sdl_pad_audio_endpoint` renvoie -1), ticket envoyé avec correctif. En attente de l'amont.

### Plan

Fonctionne depuis le correctif du jeu (constaté par l'utilisateur le 07/12) : le problème venait bien de Longshot (`hos_sdl_pad_audio_endpoint` renvoyait -1 sous Linux), rien à changer côté Moonshine.

---
## TASK-002: Validation en jeu
**Priority:** P2 | **Tags:** validation
**Updated:** 2026-12-07 19:25

F1 25, God of War, RIDE 6, un jeu Steam Input, HDR, latence (`ds5-usbip/tests/latency/measure.py`), petits bips en jeu comparés à sunshine-ds.

### Plan

Validée en jeu par l'utilisateur le 07/12 : F1 25, God of War, RIDE 6, Steam Input, HDR, latence, bips. Reste le retard des retours haptiques quand il y a beaucoup d'effets, suivi à part (TASK-013).

---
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
