# Backlog

## TASK-010: ferriscope : erreur de protocole wp_color_manager_v1 qui tue les jeux Wine en Wayland natif
**Priority:** P2 | **Tags:** ferriscope, wayland, bug, hdr, validation
**Updated:** 2026-12-07 17:18

Constaté le 07/12 dans SteamBox (appli « Steam Big Picture », session HDR, ferriscope v0.4.0 avec moonshine v0.21.0-ds5.4). FC 27 sous proton-cachyos 11 avec `PROTON_ENABLE_WAYLAND=1` démarre en Wayland natif, puis Wine est tué au bout d'environ 10 s :

```
err:waylanddrv:waylanddrv_unix_read_events Protocol error on wp_color_manager_v1#81 with code 1
err:waylanddrv:wayland_read_events_thread Failed to read events from the compositor, terminating process
```

**Corrigé en amont (07/12) :** ferriscope v0.5.1 (commit 6fc3c4c, ticket https://github.com/hgaiser/ferriscope/issues/6 fermé), repris par Moonshine v0.22.0 et donc par la v0.22.0-ds5.5. Cause confirmée : le WSI du pilote Vulkan (swapchain SDR) et Wine (swapchain HDR) créent chacun un `wp_color_management_surface_v1` sur la même surface ; ferriscope en accepte maintenant un par liaison du gestionnaire. Un autre utilisateur confirme sur le ticket que ça marche.

**Reste :** vérifier FC 27 en Wayland natif et en HDR une fois la ds5.5 dans SteamBox (couche WSI 0.5.1 avec le binaire).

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
