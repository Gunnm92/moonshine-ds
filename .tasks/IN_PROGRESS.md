# In Progress

## TASK-025: Proposer à hgaiser les correctifs pour le fonctionnement en Docker
**Priority:** P2 | **Tags:** upstream, conteneur
**Updated:** 2026-12-23 18:34

Quatre correctifs de `dualsense-pipewire` (TASK-024) sont utiles à tout Moonshine en conteneur, sans rapport avec la DualSense : `/dev/uinput` sans CUSE (b0d4fee), bus de `DBUS_SESSION_BUS_ADDRESS` (fb7055f), contrôle d'inhibition (83c2c71), arrêt avec le panneau ouvert (7c77744).

### Plan

- Contexte amont : Dockerfile refusé (#88), protocole pour périphériques gérés par l'hôte refusé (#330), #319 et #325 fusionnées après simplification. Donc des correctifs généraux et petits, pas une « prise en charge de Docker ».
- Quatre branches locales, un commit chacune, depuis `upstream/main` 113af22, sans rien de la DualSense : `fix/ui-connections-on-stop`, `fix/sandbox-session-bus`, `fix/healthcheck-inhibit-sleep`, `fix/uinput-without-cuse`. Tests, clippy et doc OK par branche (recompilation forcée : le dossier de compilation partagé donnait de faux résultats).
- Panneau ouvert, mesuré en conteneur jetable (`test-local/amont/mesure/arret.sh`, 2 passages) : `main` ne s'arrête pas en 15 s après SIGTERM ; avec le correctif, environ 110 ms.
- Point à discuter : `/dev/uinput` réel, les périphériques ne portent pas la marque de la session. Dit dans la PR, réglage proposé.
- Textes prêts dans `test-local/amont/pr/`. Reste : accord de l'utilisateur, puis pousser les branches sur `origin` et ouvrir les PR.

---
## TASK-023: DualSense USB sur le main amont (PipeWire)
**Priority:** P2 | **Tags:** dualsense, upstream
**Updated:** 2026-12-23 18:25

Porter la DualSense USB/IP sur le `main` de hgaiser (653e84b, PipeWire privé par session), branche `dualsense-pipewire`. SteamBox garde la version de `dualsense` jusqu'à validation.

### Plan

- Branche `dualsense-pipewire`, dossier de travail `/config/workspace/moonshine-ds-pipewire`, poussée sur `origin` : 9c5bcd3 (haptiques 1 ms, PR possible seule) et cdb44be (DualSense USB en option). Reprise du `main` amont et correctifs de conteneur : TASK-024, faite.
- Crate `ds5-usbip` reprise (messages en anglais, nouvel essai si un port est pris). `[stream.control.gamepad] dualsense = "usbip"`, `"uhid"` par défaut, repli sur uhid. `PadCard` : `sysfs.path` de la carte son USB.
- **Haptiques en blocs de 1 ms (décision de l'utilisateur, pas 5 ms)** : horloge propre à 1 kHz pour la carte, boucle de contrôle à 1 ms tant qu'un jeu a le son de la manette ouvert. `pacat` → file d'envoi : ~1,1 ms contre ~8,5 ms (3 passages chacun). Haut-parleur en 120 trames. Issue amont hgaiser/moonshine#336, complément publié le 23/12.
- **GoW dans SteamBox (23/12) : OK sous GE-Proton 11-19 et sous proton-cachyos 11.0-20261204** (là où la manette Bluetooth de l'amont n'était pas reconnue). Mesuré avec la sonde, avant le rebase : jeu relié à la carte 4 canaux, cycle de 48 trames, ~48 000 trames/s, crêtes à pleine échelle dans l'action. Vibrations non ressenties (Mac).
- Ratés PipeWire côté jeu par rafales (~0,2 % des cycles sous GE-Proton, moins sous cachyos) : locaux, pas réseau ; `pipewire` et `pad-card` sans priorité temps réel, à examiner. Lags de l'image : pertes entre serveur et client (VPN).
- Écran blanc du premier essai (conteneur à part) : Xid 39 / DEVICE_LOST, cause non établie ; mémoire vidéo presque pleine (ComfyUI 18,6 Go). Pas revu avec ComfyUI arrêté.
- SteamBox a la version rebasée 7c77744, sans sonde : la carte son de la manette n'y est créée que si le client annonce `0x8000` (pas le Mac). Retours arrière : voir TASK-024. Essais dans SteamBox, pas dans un conteneur à part.
- Reste : ressenti et latence complète avec un client `0x8000` où la DualSense est en USB (moonlight-qt ds5.7), y compris après une coupure de la manette, résultat à poster sur #336 ; ratés PipeWire ; haut-parleur `0x5533`/`0x5535` dans moonlight-qt.

---
## TASK-022: Tester les haptiques DualSense du main amont (653e84b)
**Priority:** P2 | **Tags:** dualsense, upstream
**Updated:** 2026-12-23 17:07

hgaiser a ajouté sa version des haptiques DualSense (8a1ba32) : manette uhid Bluetooth et carte son 4 canaux PipeWire, sans `sysfs.path` ni parent USB. Vérifier quels jeux la font marcher (God of War, RIDE 6, F1 22 ; GE-Proton et proton-cachyos) avant de répondre sur hgaiser/moonshine#324.

moonlight-qt ds5.7 annonce déjà `LI_CCAP_HAPTICS_PCM` (0x8000) et lit `0x5601` : pas de changement client pour les haptiques. Le haut-parleur (`0x5533`/`0x5535`) n'est pas lu.

### Plan

- Fait le 23/12 depuis le Mac, God of War Ragnarök (journaux et relevés du registre dans `test-local/amont/`, non suivi) :
  - nous (USB/IP), GE-Proton 11-19 et proton-cachyos 11.0-20261204 : manette reconnue, flux 4 canaux ;
  - hgaiser 653e84b (uhid Bluetooth), GE-Proton : reconnue, flux 4 canaux ouvert mais presque muet, vibrations probablement par les rapports Bluetooth (échantillons 8 bits) ;
  - hgaiser, proton-cachyos : pas reconnue, pas de flux.
- Cause : GE-Proton présente la DualSense Bluetooth au jeu comme USB (`HID\VID_054C&PID_0CE6&MI_03`, code `PROTON_DUALSENSE_BT_AS_USB`) ; proton-cachyos la présente en `BTHENUM`. Pas une preuve que le jeu refuse le Bluetooth sous Windows.
- Réponse publiée sur #324 le 23/12. Fichier autorun d'essai supprimé, SteamBox relancé.
- Le lanceur garde GE-Proton en Big Picture sous Moonshine (choix de l'utilisateur, wsquashfs-launcher TASK-054 rejetée).
- Reste (facultatif) : vibrations ressenties à la maison avec moonlight-qt ds5.7 sur la version de hgaiser, RIDE 6, F1 25.

---
## TASK-017: Proposer le support DualSense en amont (hgaiser/moonshine)
**Priority:** P3 | **Tags:** dualsense, upstream
**Updated:** 2026-12-23 17:01

Découpage en étapes 0 à 5, sources et points bloquants : `docs/plan.md`, section « Proposer la DualSense en amont ».

Ouvert le 20/12 : demande hgaiser/moonshine#324 (étape 0), PR #325 (étape 1, `CONFIG_PROC_CHILDREN`) et #326 (étape 2, index du micro), rattachées à #324.

### Plan

- #325 fusionnée le 23/12 (hgaiser l'a réduite à `stat` seul) ; #326 et #323 fermées, remplacées par le PipeWire privé par session (#328).
- hgaiser a ajouté ses propres haptiques DualSense (8a1ba32, uhid Bluetooth) et le transfert USB par `vhci` (d8b58aa).
- Essais comparés dans TASK-022 ; réponse publiée sur #324 le 23/12 (https://github.com/hgaiser/moonshine/issues/324#issuecomment-8001265430) : propose une DualSense USB en option, désactivée par défaut, sur ses messages et son `vhci`.
- En attente de sa réponse avant de préparer du code.
- À prévoir : fusion de `upstream/main` lourde (sink DualSense à réécrire pour PipeWire, une douzaine de fichiers en conflit).

---
## TASK-013: Retours haptiques en retard quand il y a beaucoup d'effets
**Priority:** P2 | **Tags:** dualsense, bug
**Updated:** 2026-12-20 09:47

Signalé le 07/12 : quand un jeu envoie beaucoup d'effets haptiques, une file semble se remplir vite et se vider lentement. Des vibrations continuent après la fin de l'effet en jeu.

Endroits où ça peut s'accumuler, côté serveur :
- tampon de lecture Pulse du flux du jeu vers le sink DualSense (`PlaybackBuffer::new_positional`, `target_length` choisi par le client, `pulse_server/commands.rs`) ;
- file entre l'horloge audio et la boucle de contrôle : `crossbeam_channel::bounded(CHANNEL_CAPACITY)`, 256 morceaux, soit environ 256 ms (`src/session/stream/dualsense_audio.rs`) ;
- canal ENet 8, paquets haptiques de 48 trames.

Côté client : la file de lecture de moonlight-qt / ds5-usbip, si elle consomme moins vite que le serveur produit (écart d'horloge, pas de suppression quand elle déborde).

À faire d'abord : mesurer le remplissage de chaque file pendant un effet long (journal du nombre de morceaux en attente, `len()` du canal), puis plafonner la latence (jeter le plus ancien au-delà d'un seuil, plutôt que tout jouer en retard).

### Plan

- Sonde serveur (binaire 3070342d, installé dans SteamBox le 07/12) : pendant le retard dans God of War, 0 à 3 tops perdus sur 5001, tampon du jeu ≤ 42 ms (son maxlength), file vers ENet ≤ 4 ms, aucun échec d'envoi. Serveur hors de cause.
- Client moonlight-qt ds5.7 : file bornée (20 ms + 8 ms ALSA), peu probable.
- Suspect : DS5Dongle en Bluetooth. Firmware awalol : `bt_write` met les rapports dans `send_fifo` (10 éléments, `bt.cpp:150`), vidée seulement sur `L2CAP_EVENT_CAN_SEND_NOW`. Pleine, elle jette le NOUVEAU rapport et garde les anciens (`bt.cpp:855`) : si le Bluetooth suit moins vite que le temps réel, environ 10 rapports × 21 ms ≈ 200 ms de retard figés tant que l'audio continue (le maintien ±1 LSB de moonlight-qt empêche la file de se vider). Plus le tampon interne de la manette (`audio_buffer_length`, 48 par défaut).
- À confirmer : quel firmware est flashé, et la trace série `[L2CAP bt_write] Error: Failed to add packet to send FIFO` pendant le retard.
- Correctif envisagé (firmware) : file pleine → jeter le plus ancien rapport audio, ou plafonner la file audio à 2-3 rapports.
- Sonde serveur retirée du code le 20/12 (copie : /config/.menage-sonde-haptique.patch).

---
