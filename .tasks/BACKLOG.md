# Backlog

## TASK-011: Fusionner la prochaine Moonshine amont (ferriscope 0.5.0, overlay de performances)
**Priority:** P3 | **Tags:** release, amont, ferriscope
**Updated:** 2026-12-06 23:48

À faire dès que hgaiser/moonshine publie la version qui suit la v0.21.0 (sa branche principale utilise déjà ferriscope 0.5.0 depuis le 05/12) : fusionner dans la branche `dualsense` et publier une ds5.5.

**Ce qu'apporte ferriscope 0.5.0 :** l'overlay de performances de Steam. Avec `--mangoapp` (`CompositorConfig::mangoapp`, demande `steam` et `xwayland`), ferriscope lance `mangoapp`, et le réglage « Overlay de performances » du menu d'accès rapide fonctionne. `mangoapp_dir` donne le dossier du fichier de config que Steam réécrit : l'appli hébergée doit le voir au même chemin.

**À prévoir côté SteamBox :**
- `mangoapp` (paquet mangohud) dans l'image ;
- l'option côté Moonshine (voir comment l'amont l'expose dans `config.toml`) ;
- la couche WSI (`libferriscope_wsi.so`) et le binaire doivent rester de la même version : installer depuis l'archive de la release.

**Ne corrige pas** ferriscope#6 (HDR et Wayland natif, voir TASK-010) : `colour_management.rs` est inchangé en 0.5.0. Vérifier à la fusion si une version plus récente le corrige.

Pièges de fusion connus : `cargo build --locked` échoue après une fusion amont (relancer sans `--locked`, puis committer Cargo.lock) ; upload gh en 408 → passer par curl (voir mémoire project-moonshine-steambox).

---
## TASK-010: ferriscope : erreur de protocole wp_color_manager_v1 qui tue les jeux Wine en Wayland natif
**Priority:** P2 | **Tags:** ferriscope, wayland, bug, hdr
**Updated:** 2026-12-06 23:43

Constaté le 07/12 dans SteamBox (appli « Steam Big Picture », session HDR, ferriscope v0.4.0 avec moonshine v0.21.0-ds5.4). FC 27 sous proton-cachyos 11 avec `PROTON_ENABLE_WAYLAND=1` démarre en Wayland natif, puis Wine est tué au bout d'environ 10 s :

```
err:waylanddrv:waylanddrv_unix_read_events Protocol error on wp_color_manager_v1#81 with code 1
err:waylanddrv:wayland_read_events_thread Failed to read events from the compositor, terminating process
```

**Amont :** ticket déjà ouvert, https://github.com/hgaiser/ferriscope/issues/6 (« Game crash when entering HDR rendering », 03/12, même erreur `the surface already has a colour management object`, sans réponse). Non corrigé en v0.5.0 : `colour_management.rs` inchangé.

**Analyse du code (07/12) :** `destroyed()` remet bien le marqueur à zéro, donc ce n'est pas un objet oublié (hypothèse précédente fausse). L'erreur est conforme au protocole : un second `get_surface` arrive sur la même `wl_surface` alors que le premier objet existe encore. Piste non prouvée : `winewayland` et le WSI Wayland du pilote NVIDIA (qui utilise aussi `wp_color_management_v1`, cf. `ferriscope-wsi/src/colour.rs`) en créent chacun un.

Sous `moonshine-gamescope` et avec le pilote X11 de Wine, pas de souci.

**Débloque :** SteamBox TASK-001.

---
## TASK-008: Steam n'affiche que « Moonshine microphone » dans ses sorties audio
**Priority:** P2 | **Tags:** audio, steam, bug
**Updated:** 2026-12-06 22:29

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

---
## TASK-006: Monitoring de la DualSense dans le panneau web
**Priority:** P2 | **Tags:** dualsense, web
**Updated:** 2026-12-06 04:45

Idée du 05/12, reprise de la page « DualSense » de sunshine-ds : état en direct de chaque manette USB/IP (emplacement vhci, carte son, flux haptique/haut-parleur actif, débit, derniers retours), pour voir d'un coup d'œil si tout passe.

Nommer l'emplacement « Emplacement USB (vhci) » et non « port » (pris pour un port réseau).

---
## TASK-005: Haut-parleur de la DualSense dans Longshot
**Priority:** P3 | **Tags:** dualsense, audio, amont
**Updated:** 2026-12-06 04:45

Non géré sous Linux (`hos_sdl_pad_audio_endpoint` renvoie -1), ticket envoyé avec correctif. En attente de l'amont.

---
## TASK-004: Micro de la DualSense en jeu
**Priority:** P4 | **Tags:** dualsense, audio
**Updated:** 2026-12-06 04:45

Idée du 02/12, pour plus tard. Aujourd'hui le micro de Moonshine ne vient que du flux navigateur (`session/browser.rs`) ; le protocole Moonlight n'a pas de canal pour le micro.

**Piste :**
- moonshine-ds : une source Pulse par manette, imitée de la carte USB (`alsa_input.usb-Sony_…DualSense…`, comme la sortie déjà imitée dans `pulse_server`), mise en source par défaut tant que la manette est là ; paquets Opus reçus du client sur le canal ENet 8 (nouveau type, p. ex. `0x5603`, décodage repris de `audio/microphone.rs`) ; signal « une appli enregistre » renvoyé au client ;
- moonlight-qt : capter l'entrée audio USB du DS5Dongle, encoder en Opus, envoyer, annoncer un `featureFlag` ;
- d'abord vérifier que le dongle expose bien une entrée (`arecord -l` sur le client).

**Limite :** les jeux qui cherchent le micro rattaché à la manette (et non le micro par défaut) ne le trouveront pas, comme pour le haut-parleur de Longshot.

---
## TASK-003: Avertissement « Sleep inhibit » à chaque démarrage
**Priority:** P4 | **Tags:** bug
**Updated:** 2026-12-06 04:45

Mineur. L'avertissement « Sleep inhibit » (`ServiceUnknown` sur `org.freedesktop.login1`, avec le conseil « groupe moonshine ») revient à chaque démarrage. `check_inhibit` (`src/healthcheck.rs`) interroge logind sans regarder `inhibit_sleep = false`. Or il n'y a pas de logind dans l'image SteamBox, exprès. Sans effet sur le streaming.

**Correctif :** ne lancer ce contrôle que si `inhibit_sleep` vaut `true`, à mettre dans la prochaine release.

---
## TASK-002: Validation en jeu
**Priority:** P2 | **Tags:** validation
**Updated:** 2026-12-06 04:45

F1 25, God of War, RIDE 6, un jeu Steam Input, HDR, latence (`ds5-usbip/tests/latency/measure.py`), petits bips en jeu comparés à sunshine-ds.

---
## TASK-001: Client moonlight-qt ds5.7 à vérifier en jeu
**Priority:** P2 | **Tags:** validation, dualsense
**Updated:** 2026-12-06 04:45

Maintien du flux du dongle : vaut aussi pour sunshine-ds, à vérifier en jeu sous SteamBox actuel.

---
