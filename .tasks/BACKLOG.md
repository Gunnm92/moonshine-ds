# Backlog

## TASK-012: Wine en Wayland natif sous ferriscope : couleurs criardes et HDR jamais activé
**Priority:** P3 | **Tags:** ferriscope, wayland, hdr, couleurs
**Updated:** 2026-12-07 18:09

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
