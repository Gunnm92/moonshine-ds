# moonshine-ds — plan

Fork de [Moonshine](https://github.com/hgaiser/moonshine) (Rust, BSD-2), dont le
but est de **remplacer sunshine-ds dans SteamBox** tout en gardant ce que
sunshine-ds apporte à la DualSense :

- une vraie DualSense USB/IP (backend de [ds5-usbip](https://github.com/Gunnm92/ds5-usbip)),
  avec une carte son USB pour les haptiques HD et le haut-parleur ;
- les haptiques et le haut-parleur envoyés dans la session Moonlight
  (`0x5601`/`0x5602`, format Vibepollo/Nonary), lus par le fork moonlight-qt
  `ds5-low-latency` ;
- les réglages côté serveur (page « DualSense »).

Moonshine a été essayé sur AIBox (01/12) et y fonctionne bien. On le choisit
parce que chaque flux tourne dans son propre compositeur Wayland sans écran :
plus besoin du dongle HDMI factice, plus de capture KMS ni de correctif `0009`,
et une appli par bac à sable (bubblewrap).

Règle : ne pas sauter la phase 0. Chaque phase a ses critères de validation.

## Ce qui existe déjà dans Moonshine (01/12, upstream a3fc857)

| Sujet | Où | Constat |
|---|---|---|
| DualSense virtuelle | `src/sandbox/mod.rs` (l. 208), inputtino `PS5Joypad` | uhid + hidraw, **sans carte son** : pas d'haptiques HD ni de haut-parleur |
| Retours vers le client | `src/session/stream/control/mod.rs`, `feedback` | rumble `0x010b`, `0x5500` gâchettes, `0x5501` mouvement, `0x5502` LED, `0x5503` effets de gâchettes |
| Réseau de contrôle | crate `tokio-enet` 0.1.0 (pas la libenet C) | envoi en `ReliableSequenced` sur le canal 0 ; comportement du *packet throttle* à vérifier |
| Manettes de la session | `src/sandbox/devices.rs`, `hostdev.rs` | reconnues par le préfixe de `phys` (uhid) ou annoncées (uinput) ; les `hidraw` de manettes de l'hôte sont **masqués** dans le bac à sable |
| Son des applis | `src/session/stream/audio/pulse_server/` | serveur Pulse interne, un seul sink `moonshine` ; `/dev/snd` est bien visible dans le bac à sable |
| Réglages | `src/config.rs` (TOML), `ui/` | `GamepadConfig` existe déjà (bouton Home) |

## Ce qu'il faut reprendre de sunshine-ds

| Correctif sunshine-ds | Dans moonshine-ds |
|---|---|
| libvirtualhid `UsbipGamepad` + ds5-usbip | Phases 1-2 (portage en Rust de ds5-usbip, décidé le 01/12) |
| `0001` destination RTP automatique, `0008` choix de la voie | Abandonnés (01/12) : pas de RTP, le fork moonlight-qt est exigé |
| `0002`/`0006` page DualSense | Phase 4 (réglages TOML + interface web de Moonshine) |
| `0003` recréer une manette dont le profil change | Phase 2 (à vérifier dans `gamepad.rs`) |
| `0004` son de la manette dans la session | Phase 3, **réécrit depuis le protocole** (voir Licences) |
| `0005` pas de throttle ENet | Phase 3 (selon ce que fait `tokio-enet`) |
| `0007` pas d'envoi des silences | Phase 3 |
| `0009` capture au changement d'image | Inutile : Moonshine est le compositeur |

## Licences

- Moonshine est en BSD-2. Le code de ds5-usbip est à nous. Le code de `0004`
  vient de Vibepollo, qui est sous GPL : **ne pas le copier**, réécrire
  l'envoi `0x5601`/`0x5602` à partir du protocole (paquets, canal, tailles de
  blocs). Ainsi moonshine-ds reste BSD-2 et ses morceaux génériques peuvent
  être proposés en amont.
- Vérifier la licence d'inputtino (MIT) avant d'y toucher.

## Phase 0 — Mesures et essais (sans code dans Moonshine)

But : lever les inconnues avant de rien porter.

1. **Construire moonshine-ds** (`cargo build --release`), avec `BUILD_JOBS`
   limité (voir l'OOM du build Sunshine).
2. **Moonshine dans un conteneur** (essai à part, pas SteamBox) : bubblewrap,
   espaces de noms utilisateur, Vulkan Video sur le GPU NVIDIA (pilote 620),
   `/dev/uhid` et `/dev/uinput`. Noter ce que Docker doit autoriser
   (capacités, seccomp, `--device`).
3. **DualSense uhid de Moonshine telle quelle**, avec moonlight-qt
   `ds5-low-latency` et une vraie DualSense côté client : vibrations, gâchettes
   adaptatives, LED, gyroscope, pavé tactile, batterie, sous Proton (F1 25, God
   of War, RIDE 6). Ça donne la référence de ce qui manque.
4. **Chemin du son de la DualSense** (la question clé) : un jeu sous Proton
   doit associer la sortie audio à la manette. Les jeux passent par le
   serveur Pulse de Moonshine et ne voient donc pas la carte ALSA de la
   DualSense USB/IP. Essayer, avec une DualSense USB/IP branchée à la main
   (`ds5-usbip-local`) dans le bac à sable :
   - a. le jeu ouvre-t-il la carte ALSA directement ? (Proton
     `PROTON_KEEP_SONY_AUDIO_ENDPOINT_VISIBLE=1`,
     `PROTON_SONY_WINDOWS_DEVICE_NAMES=1`) ;
   - b. sinon, un second sink dans le serveur Pulse de Moonshine, qui porte
     les propriétés de la carte (nom, `device.bus=usb`, chemin sysfs, numéro
     de série), suffit-il pour que le jeu l'associe à la manette ? Si oui,
     Moonshine lit le PCM directement, sans repasser par ALSA ni par USB/IP.
5. **`tokio-enet`** : a-t-il un *packet throttle* qui jette les paquets non
   fiables quand le RTT varie (le problème corrigé par `0005`) ? Mode
   non fiable disponible ?
6. **Latence d'image** : Moonshine contre sunshine-ds sur le même jeu, avec
   le même client (même méthode que `tests/latency` de ds5-usbip, ou mesure
   photo).

Validation : un compte rendu dans ce fichier, avec pour chaque point une
réponse oui/non et ses chiffres ; choix du chemin du son (4a, 4b, ou autre).

## Phase 1 — Portage de ds5-usbip en Rust

Décidé le 01/12 : **portage en Rust** plutôt qu'une interface C au-dessus du
C++. sunshine-ds étant appelé à disparaître, la bibliothèque C++ n'aurait plus
que Moonshine comme utilisateur ; un module Rust (BSD-2) évite deux langages
et reste proposable en amont. ds5-usbip devient la **référence figée** (plus
de nouvelles fonctions) : on le relit pour porter, on s'en sert pour comparer.

Source (`ds5-usbip/src/usbip/`, ~2 100 lignes) : `usbip_protocol.hpp`,
`usbip_session.cpp`, `dualsense_device.cpp`, `dualsense_descriptors.hpp`,
`vhci.cpp`. `haptics_rtp.cpp` (~300 lignes) **n'est pas porté** (pas de RTP).

1. Crate `ds5-usbip` dans l'espace de travail moonshine-ds (`ds5-usbip/`) :
   - protocole USB/IP (en-têtes, `CMD_SUBMIT`/`RET_SUBMIT`, `UNLINK`,
     transferts isochrones) ;
   - modèle de la DualSense : descripteurs recopiés tels quels, requêtes
     standard, HID (`GET/SET_REPORT`, rapports de fonction) et audio ;
     rapports d'entrée ; rapports de sortie → rappel (vibrations, gâchettes,
     LED) ; PCM reçu → rappel en blocs de 1 ms (4 canaux, 48 kHz) ;
   - attache au `vhci` (port libre, `socketpair`, `attach`/`detach` dans
     sysfs) ; `Drop` détache.
2. Tests : tests unitaires (analyse des requêtes, descripteurs, rapports) ;
   test client USB/IP de ds5-usbip (`tests/usbip_client_test.py`) rejoué
   contre la version Rust pour comparer les réponses à la version C++.
3. Un petit outil `ds5-usbip-local` en Rust (équivalent de l'outil C++) pour
   l'essai en conteneur.

Validation : l'outil Rust crée la DualSense USB/IP dans le conteneur d'essai
(`vhci_hcd.0`) ; `lsusb`, `hidraw` et la carte son apparaissent puis
disparaissent à l'arrêt ; un son joué sur la carte arrive bien dans le rappel
PCM (`--dump`), comme avec l'outil C++.

## Phase 2 — DualSense USB/IP dans Moonshine

1. Réglage `gamepad.dualsense = "uhid" | "usbip"` ; retour automatique à
   uhid si `vhci_hcd` manque.
2. Nouveau type de manette à côté d'inputtino : traduire les entrées Moonlight
   (boutons, sticks, gâchettes, pavé tactile, mouvement, batterie) en rapports
   DualSense ; rapports de sortie → `FeedbackCommand` (rumble, LED, effets de
   gâchettes).
3. Bac à sable : reconnaître les nœuds de la manette USB/IP comme ceux de la
   session (port vhci connu, chemin sysfs) au lieu du préfixe de `phys`, et
   ne pas masquer son `hidraw` ; rendre sa carte son visible selon le choix de
   la phase 0.
4. Recréer la manette quand le client change de profil (équivalent de
   `0003`).

Validation : en jeu, une seule DualSense vue ; gâchettes, LED, vibration
classique, gyroscope et pavé tactile au moins aussi bons qu'avec uhid.

## Phase 3 — Son de la manette dans la session Moonlight

1. Récupérer le PCM 4 canaux de la manette (chemin choisi en phase 0).
2. Canaux 3-4 → haptiques `0x5601`, en blocs de 1 ms ; canaux 1-2 →
   haut-parleur `0x5602`, en blocs de 240 trames ; chiffrés, canal ENet 8,
   non fiables. Négociation avec le client comme Vibepollo
   (« haptics=true speaker=true »).
3. Pas d'envoi des silences ; pas de throttle ENet sur ces paquets.

Validation : `tests/latency/measure.py` de ds5-usbip donne ≤ 30 ms de médiane
et 60/60 salves (référence sunshine-ds : ~29 ms) ; haptiques ressenties dans
God of War et F1 25, haut-parleur dans FC 27.

## Phase 4 — Réglages

Dans le TOML et l'interface web de Moonshine : type de DualSense
(uhid/USB/IP), gain des haptiques côté serveur s'il est encore utile.

Décidé le 01/12 : **pas de RTP**. Le son de la manette ne passe que par la
session Moonlight, et le client doit être le fork moonlight-qt
`ds5-low-latency`. Le repli RTP + ds5-usbip-client pour Moonlight officiel
n'est pas repris.

Validation : réglages appliqués à la session suivante, sans redémarrer
Moonshine.

## Phase 5 — SteamBox

1. Image : Moonshine à la place de Sunshine, avec bubblewrap, les espaces de
   noms et les accès de la phase 0.2 ; `vhci_hcd.0` monté comme aujourd'hui.
2. Applis : Steam Big Picture (appli par défaut de Moonshine) ; équivalent du
   mode SteamOS (gamescope) à voir ; HDR.
3. Retrait de ce qui ne sert plus : KWin de streaming, dongle HDMI,
   `setcap cap_sys_admin`, règle WirePlumber `52-ds5-usbip.conf` si le son
   ne passe plus par PipeWire. Le bureau Selkies/Plasma reste.
4. Bascule seulement quand tout ce qui marche avec sunshine-ds marche aussi ;
   garder l'image sunshine-ds pour revenir en arrière.

Validation : une soirée de jeu complète sur SteamBox (F1 25, God of War,
RIDE 6) sans régression, et latence d'image au moins aussi bonne.

## Phase 6 — Publication

Releases de moonshine-ds (binaire + paquet) ; récupération par SteamBox comme
`prebuilt-fetch` aujourd'hui. Proposer en amont ce qui est générique (manette
dont le son passe dans la session, hooks de manettes externes).

## Compte rendu de la phase 0

### 0.1 Compilation (01/12) — faite

Conteneur jetable `archlinux:latest` (volumes Docker `moonshine-cargo` et
`moonshine-target`, `CARGO_BUILD_JOBS=8`, mémoire limitée à 24 Go). Paquets :
`base-devel clang cmake jq libc++ rust pkgconf libevdev libxkbcommon mesa opus
wayland vulkan-headers vulkan-icd-loader shaderc git` (sans `base-devel`,
`inputtino-sys` échoue : pas de `make`). Binaire et couche WSI
(`dist/install-wsi.sh`, `DESTDIR`) copiés dans `target-out/` (non suivi).

### 0.2 Moonshine dans un conteneur (01/12) — fait

Image SteamBox (`10.1.1.1:5003/steambox:latest`), point d'entrée remplacé par
`test-local/run-test.sh` (non suivi), home d'essai
`/mnt/cache/appdata/moonshine-test`. Tout ce dont Moonshine a besoin est déjà
dans l'image (bwrap, gamescope, Xwayland, systemd, glibc 2.44, opus…).

Options Docker nécessaires : `--network host --runtime nvidia`
(`NVIDIA_DRIVER_CAPABILITIES=all`), `--cap-add SYS_ADMIN SYS_NICE NET_ADMIN`,
`seccomp=unconfined apparmor=unconfined label=disable`, **`systempaths=unconfined`**,
`--device /dev/uhid /dev/uinput /dev/fuse`, `/dev/input` monté.

Pièges trouvés :

- **bwrap « Can't mount proc on /proc »** même avec `systempaths=unconfined` :
  le runtime nvidia monte un fichier sur `/proc/driver/nvidia/params`, `/proc`
  n'est plus « entièrement visible » et le noyau refuse le `/proc` d'un
  espace de noms utilisateur. **Correctif** : monter un second `/proc` intact
  en root au démarrage (`mount -t proc proc /run/fullproc`).
- `/dev/uhid` en `root:root 600` : `chgrp input` + `chmod 660` et règles
  `60-moonshine.rules`, `72-moonshine-isolation.rules` ; `systemd-udevd` lancé
  dans le conteneur (Moonshine suit les événements udev).
- **Pas de CUSE sur Unraid** (ni `/dev/cuse`, ni `cuse.ko`) : le proxy uinput
  ne démarre pas, donc Steam Input ne peut pas créer ses manettes virtuelles
  dans le bac à sable (avertissement seulement). Sans effet pour les jeux qui
  lisent la DualSense directement (Steam Input coupé) ; sinon, compiler
  `cuse.ko` pour le noyau Unraid.
- Pas de D-Bus système (logind) : pas d'inhibition de veille, sans effet.
- **`/dev/shm` de 64 Mo** (défaut Docker) : le processus GPU de Steam (CEF)
  échoue (`AllocateRingBuffer() failed`), Big Picture n'affiche rien, Moonlight
  dit « aucune vidéo ». Correctif : `--ipc host --shm-size 2g` comme SteamBox.
- **Nœuds `/dev/input` de l'hôte en GID 71** (groupe input d'Unraid, sans nom
  dans l'image) : `arcade` doit rejoindre ce groupe (comme `init-system` de
  SteamBox).
- **Noyau Unraid sans `CONFIG_PROC_CHILDREN`** : pas de
  `/proc/<pid>/task/<tid>/children`. Le helper de Moonshine ne trouvait pas
  l'espace de noms de montage imbriqué de Steam (steamrt3) : la manette n'y
  était qu'un fichier vide (`ENOTTY` à l'ouverture). **Correctif moonshine-ds**
  (`device_helper.rs`) : sans `children`, chercher les enfants par le `ppid` de
  `/proc/<pid>/stat`. Générique, à proposer en amont.
- **Cgroup « devices » de Docker** : sans règles, `EPERM` à l'ouverture de
  `hidraw`/`event`. Règles de SteamBox : `c 13:* rmw` (input), `c 226:* rmw`
  (DRI), `c 242:* rmw` (hidraw, majeur dynamique), `c 116:* rmw` (ALSA).

Commande complète : `test-local/start-container.sh` (non suivi).
**01/12, 18 h : Steam Big Picture streamé depuis le conteneur, DualSense
détectée.**

Diagnostics (`moonshine healthcheck`) : RTX 3090, pilote 620.292, Vulkan 1.4 ;
codecs H.264, HEVC, HEVC 10 bits, 4:4:4 (**pas d'AV1** sur cette carte) ;
DMA-BUF, WSI, Xwayland, bac à sable : OK.

### 0.3 DualSense uhid en jeu (01/12) — fait

Ressenti utilisateur : « tout fonctionne » (gâchettes, LED, vibrations,
gyroscope, pavé tactile). Les « haptiques » de Moonshine sont la vibration
d'inputtino (`GamepadEnableHaptics` = vibration classique), pas les
haptiques HD par la carte son : celles-ci restent l'objet des phases 1-3.

### 0.6 Latence d'image (01/12) — ressenti

Plus fluide que SteamBox (sunshine-ds), y compris le ressenti des vibrations.
Pas de mesure chiffrée ; à refaire avec `tests/latency` si besoin d'un
chiffre.

### 0.5 `tokio-enet` (01/12) — fait

`tokio-enet` 0.1.1 reprend le *packet throttle* d'ENet C : les paquets non
fiables sont jetés quand `packet_throttle_counter > packet_throttle`. Modes :
`ReliableSequenced`, `UnreliableSequenced`, `Unsequenced`,
`UnreliableFragment`. L'équivalent de `0005` existe :
`host.peer_mut(id).configure_throttle(5000, 2, 0)` à la connexion.

### 0.4 Chemin du son — essai du 01/12 (partiel)

Code d'essai (`pulse_server`, activé par `MOONSHINE_DS_SINK=1`) : seconde
sortie `alsa_output.usb-Sony_…DualSense…analog-surround-40` (index 2,
4 canaux, `device.bus=usb`, `device.vendor.id=054c`,
`device.product.id=0ce6`, `device.serial`, `device.bus_path`…), dont les flux
sont journalisés et mis en sourdine. Appli de test « Steam DS »
(`host_gamepads = true`). DualSense USB/IP : prototype ds5-usbip `fb94a00`
(`ds5-usbip-proto --mirror /dev/hidraw<uhid>` + `ds5-usbip-attach`).

Résultats :

- Wine (proton-cachyos 11) **voit la sortie DualSense** : son sondage
  (`media.name = "format test stream"`, `fix_channels`) l'ouvre comme les
  autres sorties.
- **Avec deux DualSense** (uhid de Moonshine + USB/IP), God of War ne détecte
  plus aucune manette et n'envoie rien à la manette USB/IP (seule l'uhid :
  détectée, 18:02-18:10). Même constat que ds5-usbip sur SteamBox : une
  seule DualSense, l'USB/IP, doit être visible.
- Le miroir du prototype perd la manette uhid quand Moonlight la recrée
  (nouvelle session) et ne la retrouve pas (il cherche le nom de Sunshine).

Conclusion : le test décisif (le jeu ouvre-t-il un flux 4 canaux vers la
sortie DualSense de Moonshine ?) demande une **seule** DualSense, USB/IP,
alimentée par les entrées Moonlight : c'est la phase 2 (Moonshine crée la
manette USB/IP au lieu d'uhid). On l'y refait ; sinon, repli sur la carte
ALSA de la manette USB/IP (4a).

### 0.4 Chemin du son — piste retenue pour l'essai

D'après ds5-usbip (`docs/plan.md`, 22/11) : GE-Proton relie une sortie son à
la manette par `device.bus`, `device.vendor.id`, `device.product.id` côté
Pulse/PipeWire, **à condition que la manette HID ait un vrai parent USB**
(ContainerId). Essai 4b donc : DualSense USB/IP pour le HID + sortie
« DualSense » 4 canaux dans le serveur Pulse de Moonshine avec ces
propriétés.

## État

- [x] Fork créé (01/12) : `Gunnm92/moonshine-ds`, `upstream` = hgaiser/moonshine.
- [x] Correctif `device_helper` : enfants par `ppid` sans `CONFIG_PROC_CHILDREN`.
- [x] Phase 0 (01/12) : 0.1, 0.2, 0.3, 0.5, 0.6 faits ; 0.4 partiel (Wine
  voit la sortie DualSense ; test du flux 4 canaux reporté en phase 2, il
  faut une seule DualSense USB/IP).
- [x] Phase 1 (01/12) : crate `ds5-usbip` (protocole, session, modèle,
  vhci, `LocalAttachment`, outil `ds5-usbip-local`), 58 tests. **Validée en
  direct** dans le conteneur d'essai : USB `054c:0ce6`, `hidraw` et carte son
  apparaissent, PCM 4 canaux reçu **identique bit pour bit** à ce qui est
  joué (`aplay`, après 20 ms de silence de démarrage), cadence temps réel
  (2,1 s pour 2 s), détachement propre à l'arrêt.
- [x] Phase 2 (01/12, 19 h) : `[stream.control.gamepad] dualsense = "usbip"`
  (repli uhid), `Gamepad` avec une variante USB/IP (`UsbipDualSense`), retours
  (vibrations, LED, gâchettes) vers le client, nœuds annoncés au bac à sable.
  **Validé en direct** : une seule DualSense (USB/IP, port vhci 0), reconnue
  dans Steam et God of War : icônes PlayStation, gâchettes adaptatives, LED,
  pavé tactile et gyroscope fonctionnent (ressenti utilisateur).
- [x] **Essai 0.4 refait : chemin 4b validé (01/12, 19 h 11).** Avec
  `sysfs.path` (carte son de la manette USB/IP, que winepulse suit jusqu'au
  parent USB) et `device.vendor.id=0x054c` / `device.product.id=0x0ce6` au
  format PipeWire, God of War ouvre un **flux 4 canaux** (FL FR RL RR,
  48 kHz, `fix_channels=false`) vers la sortie DualSense de Moonshine. Sans
  `sysfs.path` : aucun flux. Propriétés lues par winepulse (proton-cachyos
  11) : `device.bus`, `device.class`, `device.vendor.id`, `device.product.id`,
  `device.product.name`, `device.profile.description`, `sysfs.path`.
  God of War envoie aussi des rapports de sortie avec vibrations à 0
  (haptiques par l'audio).
- [x] Phase 3 (01/12, 20 h) : sortie DualSense lue (routage par position
  4.0 → 5.1, car `PlaybackBuffer` décalait RL/RR sur FC/LFE), canaux 3-4 →
  `0x5601` (blocs de 48 trames), 1-2 → `0x5602` (240 trames, génération,
  position, propriétaire), canal ENet 8 non fiable, throttle (5000, 2, 0),
  boucle de contrôle à 1 ms, silences non envoyés, liaison `0x55000009`
  (propriétaire), `x-ml-general.featureFlags` lu. Relevé toutes les 5 s
  (« DualSense audio (last 5 s) »). **Validé en direct** avec moonlight-qt
  `ds5-low-latency` : haptiques HD ressenties dans God of War et RIDE 6
  (RIDE 6 : jusqu'à ~4 900 paquets / 5 s, crête ~30 000). Un arrêt des
  haptiques constaté une fois dans RIDE 6, non reproduit.
- [x] **Latence mesurée (01/12, 21 h 15)** : `measure.py --target moonshine`
  (ds5-usbip ; départ = sonde de Moonshine `MOONSHINE_DS_PROBE` à la prise
  sur la sortie DualSense, arrivée = usbmon du dongle sur AIBox), client
  `ds5-low-latency` : 20/20 médiane 22,1 ms, puis **60/60 médiane 21,2 ms**
  (15,3-26,1, écart-type 3,3), contre ~29 ms pour sunshine-ds (même méthode,
  départ au moniteur PipeWire de la sortie DualSense). Gain ~8 ms : plus de
  passage ALSA → vhci → USB/IP → libvirtualhid. L'étalement (~10 ms en dents
  de scie) vient de l'horloge du serveur Pulse à 200 Hz (blocs de 5 ms) :
  piste, une horloge à 1 kHz pour la sortie DualSense. Les impulsions de
  mesure (20 ms, 16000) se sentent à peine ; 5 impulsions de 300 ms à 28000
  ont été nettement ressenties (chaîne validée de bout en bout).
- [x] **Cause trouvée (01/12, 23 h 30)** : témoin sunshine-ds sous SteamBox, même
  client : bips entendus. Journal de Moonshine : `Failed to send audio to
  peer: packet too large: 1020 bytes (max: 888)` — tokio-enet refuse un paquet
  non fiable plus grand qu'un MTU (C ENet, lui, fragmente). **Aucun** `0x5602`
  n'était parti (le relevé comptait avant l'envoi). Correctif : paquets
  haut-parleur de 120 trames (~520 octets) ; le relevé compte `send_failed`.
  **Validé en direct (01/12, 23 h 45)** : bips gauche/droite/stéréo et gamme de 8 notes
  entendus dans le haut-parleur de la manette (1 680 paquets, 0 échec).
- [ ] **Haut-parleur : rien entendu (01/12, 21 h 30).** Script : 3 bips
  440 Hz sur FL/FR (`pacat` dans la sortie DualSense) ; Moonshine envoie bien
  les `0x5602` (80 paquets / 5 s, crête 12000, `owner=7`, négociation
  speaker=true). Volume du haut-parleur du client par défaut (100 %).
  Conditions de rejet du client relues (propriétaire, plancher de génération
  remis à zéro à chaque session, génération, séquence, position, format) : nos
  paquets semblent conformes. Journal du client introuvable sur AIBox (sortie
  vers une socket du lanceur). **Prochain test** : le haut-parleur avec le
  même client `ds5-low-latency` sous SteamBox/sunshine-ds (validé le 29/11
  avec le client Nonary d'origine, pas revérifié depuis ds5.3). S'il échoue
  aussi → problème côté client ; sinon comparer les paquets de sunshine-ds.

## Reprise (après le 01/12)

Conteneur d'essai `moonshine-test` **arrêté** (pas supprimé) :
`docker start moonshine-test` (après `modprobe vhci-hcd` si l'hôte a redémarré,
SteamBox arrêté : mêmes ports). Recréation :
`test-local/start-container.sh` (options alignées sur SteamBox : `--ipc host`,
règles cgroup 13/226/242/116, `systempaths=unconfined`, runtime nvidia,
home = `/mnt/cache/appdata/steambox`). Lancement : `test-local/run-test.sh`
(second `/proc`, groupe input de l'hôte, udevd, `MOONSHINE_DS_SINK=1`,
`MOONSHINE_DS_PROBE=1`, journaux `info,moonshine=debug`).
Compilation : conteneur jetable `archlinux:latest` (volumes `moonshine-cargo`,
`moonshine-target`, 8 tâches max), binaire copié dans `target-out/`.
Configuration de Moonshine dans `/config/.config/moonshine/config.toml` de
SteamBox : `[stream.control.gamepad] dualsense = "usbip"`, appli d'essai
« Steam DS » (`host_gamepads`, inutile depuis la phase 2, à retirer).
Mesure : `python3 tests/latency/measure.py --target moonshine --label …`
(dépôt ds5-usbip), session Steam ouverte sans jeu.

À faire, dans l'ordre :
1. ~~Haut-parleur~~ : fait le 01/12 au soir.
2. ~~Horloge 1 kHz~~, ~~sortie DualSense par réglage~~, ~~dédoublonnage~~ : faits
   le 01/12 au soir (5 000 blocs / 5 s, haptiques validées dans God of War).
   **Piège** : le majeur de `hidraw` est dynamique (242 → 240 après le
   redémarrage d'Unraid du 01/12) ; règle cgroup `c 242:*` périmée → `EPERM`,
   wsquashfs-launcher passe en XInput (« /dev/hidraw5 illisible »), le jeu se
   rabat sur la vibration classique. `test-local/start-container.sh` lit
   désormais le majeur ; **le modèle Unraid de SteamBox doit passer à
   `c 240:* rmw`** (fait par l'utilisateur le 02/12 ; à revérifier après chaque redémarrage :
   `grep hidraw /proc/devices`).
   **Latence avec l'horloge 1 kHz (02/12, 0 h 25)** : 60/60, **médiane
   19,3 ms**, 16,7-21,8, écart-type 1,0 ms (contre 21,2 / 15,3-26,1 / 3,3 avec
   les blocs de 5 ms).
   **Client `ds5-low-latency` bloqué après la sortie d'un jeu** (02/12) : carte
   du dongle restée ouverte en `XRUN`, fil de rendu arrêté (« DualSense
   waveform output failed; reconnect the controller to retry ») ; rallumer la
   manette ne suffit pas (carte fermée, pas de nouvelle liaison), il faut
   relancer la session Moonlight. À corriger dans le fork moonlight-qt :
   rouvrir la carte après un échec au lieu d'abandonner. À vérifier : arrive-t-il
   aussi avec sunshine-ds ?
   **Impulsions courtes perdues au redémarrage du flux (02/12, 0 h 40)** :
   20 impulsions de 20 ms à 30000 → dongle 20/20 (usbmon, médiane 18,7 ms) mais
   **3 senties** ; mêmes impulsions sur un fond continu (`--bed 300`, flux
   jamais arrêté, 7261 URB) → **20/20 senties** (médiane 18,4 ms). Cause : le
   client cesse d'écrire 60 ms après le dernier échantillon non nul, la carte
   ALSA du dongle se vide et s'arrête ; chaque effet relance carte → USB →
   dongle → Bluetooth et y perd son début. Touche aussi les vrais jeux (effets
   courts isolés) et sunshine-ds (même client). **Correctif côté client** (fork
   moonlight-qt `ds5-low-latency`) : continuer à écrire du silence quelques
   secondes après le dernier son (dongle « éveillé » pendant le jeu), et rouvrir
   la carte après un échec au lieu d'abandonner (blocage `XRUN` ci-dessus).
   **Client ds5.4 (02/12, maintien du flux 5 s + relance sur erreur, AppImage
   construite en Docker, `moonlight-qt/build-ds5/build.sh`)** : 20 impulsions
   sans fond → 20/20 senties, médiane 17,5 ms (×2). Mais ressenti « par
   à-coups, comme une file qui se débloque » : le DS5Dongle met en file les blocs
   **entièrement nuls**. Essai depuis le serveur (`measure.py --dither`, ±1
   alternant au lieu des zéros) : **parfaitement régulier**. Client ds5.5 : le
   maintien écrit ±1 LSB sur les canaux 3-4 au lieu de zéros (généré sur AIBox,
   pas de réseau). Avec un fond continu envoyé par le réseau, la latence monte à
   ~25 ms (tampon du client toujours rempli) : le maintien doit rester local.
   **ds5.5** (±1 local) : encore de petits à-coups environ une impulsion sur
   deux ; usbmon 3112 URB (flux interrompu). Carte du dongle : période 96
   trames (2 ms), tampon 384 : avec 2 ms d'avance, la carte se vidait (XRUN)
   à chaque réveil tardif. **ds5.6** (avance = une période + 1 ms) : 20/20
   senties, **parfaitement régulières**, flux continu (6254 URB) ; mais
   médiane 25,2 ms (1re impulsion 19 ms, carte à l'arrêt) : les effets
   attendent derrière les 3 ms de ±1, le pré-tampon de 3 ms et l'avancée par
   période. Piste : pas de pré-tampon quand la carte tourne, et `snd_pcm_rewind`
   du ±1 en attente à l'arrivée d'un effet.
   **ds5.7, retenue (02/12, 2 h)** : pas de pré-tampon quand le maintien fait
   tourner la carte → 20/20, **médiane 23,3 ms** (18,7-24,5), flux continu,
   sensation **parfaitement régulière**. Le reste de l'écart avec 18 ms (carte
   à l'arrêt) est l'avance de maintien (une période + 1 ms), qu'on ne peut pas
   réduire sans revenir aux XRUN. `snd_pcm_rewind` du ±1 écarté :
   snd-usb-audio copie les trames dans ses URB à l'avance, le début de l'effet
   serait perdu. Installée sur AIBox (`moonlight.appimage`) ; ds5.6, ds5.5,
   ds5.4, ds5.3 gardées à côté. Fork `ds5-low-latency` poussé (7118303c), release GitHub `v6.2.0-ds5.7` (AppImage envoyée à la main), pas
   de release GitHub (Actions bloqué au niveau du compte) : AppImage construite
   par `moonlight-qt/build-ds5/build.sh` (Docker ubuntu:22.04, dépendances dans
   le volume `moonlight-deps`, ~20 min).
   Petits bips entendus en jeu (God of War) : à comparer avec sunshine-ds au
   déploiement sur SteamBox (phase 5).
   Ancienne note : horloge 1 kHz pour la sortie DualSense (étalement de 10 ms dû aux blocs
   de 5 ms).
3. Sortie DualSense normale (créée avec `dualsense = "usbip"`, une par
   manette, plus de `MOONSHINE_DS_SINK`), sonde et relevé en `debug`.
4. Rumble à 0 envoyé en boucle par God of War : dédoublonner avant d'envoyer
   au client.
5. Phase 5 : SteamBox sur Moonshine.
6. PR amont hgaiser/moonshine#215 (ouverte le 13/09, BSD-2) : dédoublonnage et
   retours non bloquants repris le 01/12 ; restent à reprendre ou à récupérer
   à sa fusion : file d'entrée manette 10 → 64, messages de contrôle
   illisibles ignorés (au lieu de couper la session), pavé tactile piloté par
   les événements tactiles de Moonlight, MAC complète des manettes virtuelles,
   règle udev (libinput ignore les manettes virtuelles). Son option
   `playstation_connection = "usb"` dépend d'un fork d'inputtino ; sans objet
   avec `dualsense = "usbip"`.
- [ ] Sortie DualSense : passer de l'essai (`MOONSHINE_DS_SINK`) au réglage
  normal (créée quand `dualsense = "usbip"`), une par manette.

## Publication (02/12)

Branche `dualsense` poussée sur Gunnm92/moonshine-ds ; release
`v0.20.0-ds5.1` (archive `usr/` : binaire, couche WSI, règles udev). Suite
SteamBox : `TODO.md` de ce dépôt (repris du TODO de SteamBox le 05/12).

## Reprise suivante (après le 02/12)

- Essais en attente sur `moonshine-test` : pavé tactile (PR 215), haptiques
  avec la sortie DualSense par manette (bcf7ef3).
- Le client ds5.7 vaut aussi pour sunshine-ds (corrections côté client
  seulement) : à vérifier en jeu sous SteamBox, ou `measure.py --target steambox`.
- Phase 5 (SteamBox sur Moonshine) : la question Steam Input est réglée
  (voir ci-dessous).

## Steam Input sans CUSE (02/12) — fait

Choix : patcher Moonshine plutôt que compiler `cuse.ko` pour le noyau Unraid.
Inventaire préalable de la bibliothèque SteamBox : Steam Input est actif par
défaut pour les jeux sans support PS5 déclaré (catégorie Steam 57 ; 59 = API
Steam Input), forcé pour Clair Obscur et Wukong, et laissé au défaut pour plus
de 300 raccourcis wsquashfs/Heroic. Seuls F1 25, God of War, RIDE 6 et
quelques autres l'ont coupé. Sans manette virtuelle, Proton cache la vraie au
jeu : pas de manette du tout. Une configuration par jeu est exclue.

Correctif (`launcher.rs`, `devices.rs`, `hostdev.rs`) : si le proxy uinput ne
démarre pas (pas de `/dev/cuse`) et que `/dev/uinput` est accessible en
écriture, le bac à sable reçoit le vrai `/dev/uinput`. La tâche des
périphériques y ajoute les périphériques d'entrée virtuels qui apparaissent
(`/sys/devices/virtual/input`, sauf ceux de Moonshine). Automatique, sans
réglage. Limite : ces périphériques ne sont pas réservés à la session
(sans effet dans SteamBox, une seule session).

Validé sur `moonshine-test` avec Clair Obscur (Steam Input forcé) :
« Microsoft X-Box 360 pad 0 » créé par Steam, ajouté au bac à sable,
ouvert par `winedevice.exe` ; tout répond en jeu. Release `v0.20.0-ds5.2`.

## Phase 5 dans SteamBox : son des jeux SDL3 et arrêt bloqué (02/12, v0.20.0-ds5.3)

**Son de Longshot vers le bureau Selkies.** Dans SteamBox, le bac à sable n'a
pas de gestionnaire systemd (cgroup du conteneur en lecture seule : « cannot
create the cgroup … Read-only file system »). Sans lui, `private_runtime`
n'était jamais construit : les applis voyaient tout `/run/user/99`, dont le
`pipewire-0` du bureau. SDL3 essaie PipeWire avant PulseAudio : Longshot
jouait vers le puits `selkies` (vu dans `pw-dump`), rien dans Moonlight ; Wine
et Steam (PulseAudio, `PULSE_SERVER`) n'étaient pas touchés. Correctif
(`launcher.rs`, `private_runtime_without_manager`) : runtime privé aussi sans
gestionnaire, avec le dossier de la session, le socket Wayland et le socket
de `DBUS_SESSION_BUS_ADDRESS` s'il est dans le runtime. Contournement côté
SteamBox en attendant : `PIPEWIRE_REMOTE` inexistant et
`SDL_AUDIO_DRIVER=pulseaudio` dans l'`env` des applis.

**Arrêt bloqué avec le panneau ouvert.** Après SIGTERM ou « Redémarrer » du
panneau, Moonshine ne sortait jamais tant qu'un onglet était ouvert :
`ui/src/lib.rs` lançait chaque connexion (HTTP, WebSocket) et chaque flux
navigateur (`stream.rs`) par `tokio::spawn` détaché, et `UiServer::drop`
n'arrêtait que les boucles d'écoute ; les connexions gardaient le backend,
donc le `SessionManager`, dont le jeton de délai retient l'arrêt global.
Correctif : `spawn_scoped`, ces tâches s'arrêtent quand le `UiServer` (et
l'émetteur `watch` qu'il garde) est libéré. Test
`connections_stop_with_the_control_panel`.

Tests : `cargo test -p moonshine-ui` 16/16 ; `cargo test --lib sandbox::`
34/35 (`profiles::delete_removes_read_only_folders` échoue en root dans le
conteneur de compilation, sans rapport).

## Passage à Moonshine v0.21.0 (04/12, v0.21.0-ds5.4)

Fusion du tag amont `v0.21.0` dans `dualsense` (12 commits restants depuis
a3fc857, sans conflit). Apports : pré-remplissage de lecture plafonné (SDL
2.0.14), `SDL_AUDIODRIVER`/`SDL_AUDIO_DRIVER=pulseaudio` dans le bac à sable
(redondant avec notre runtime privé, sans gêne), ferriscope v0.4.0 (couche
WSI recompilée), pixelforge v0.15.0, flux pyrowave vers le navigateur,
confirmation avant l'arrêt d'un stream depuis la page, scanner Epic Games.
`Cargo.lock` : seule la version de `ds5-usbip` change (0.21.0).

Tests : `cargo test -p moonshine-ui` 16/16 ; `cargo test --lib` 293/294
(`profiles::delete_removes_read_only_folders`, en root, sans rapport).
Archive reconstruite depuis celle de ds5.3 : binaire, couche WSI, README.

## Passage à Moonshine v0.22.0 (07/12, v0.22.0-ds5.5)

Fusion du tag amont `v0.22.0` dans `dualsense`. Un conflit dans
`src/session/mod.rs` (le `shared_dir` de mangoapp à côté de la sortie
DualSense). Apports :
- **ferriscope v0.5.1** : corrige ferriscope#6 (erreur `wp_color_manager_v1`
  qui tuait les jeux Wine en Wayland natif au passage en HDR : le WSI du pilote
  Vulkan et Wine ont chacun un objet sur la même surface). Couche WSI recompilée.
- **Overlay de performances de Steam** (mangoapp) : actif tout seul pour les
  applis avec `steam_integration`, aucune option. Sa config est dans
  `$XDG_RUNTIME_DIR/<session>`, déjà monté dans notre runtime privé.
  mangohud 0.8.4 est déjà dans l'image SteamBox (mangoapp démarré en session) ;
  sans mangoapp, ferriscope avertit et la session tourne sans overlay.
- Nouvelle page de lecture du navigateur, BBR pour le flux navigateur.

moonshine-ds : le micro passe à l'index Pulse 2 (il partageait l'index 1 avec
la sortie, et Steam, qui range sorties et sources par index comme sous
PipeWire, n'affichait que le micro) ; validé en direct, la sortie « moonshine »
réapparaît en 5.1 ou 7.1. Le contrôle « Sleep inhibit » ne tourne plus quand
`inhibit_sleep = false` (plus d'avertissement au démarrage dans SteamBox).

Tests : `cargo test -p moonshine-ui` 16/16 ; `cargo test --lib` 294/295
(`profiles::delete_removes_read_only_folders`, en root, sans rapport).
Binaire et couche WSI dans `target-out/ds5.5/`.

## Couche WSI corrigée pour Wine en Wayland natif (07/12, v0.22.0-ds5.6)

Avec ferriscope 0.5.1, FC 27 en Wayland natif ne plantait plus (TASK-010),
mais ses couleurs étaient criardes et la sortie ne passait jamais en HDR, avec
ou sans HDR dans le jeu ; en X11 tout était normal. Journal de la couche
(`FERRISCOPE_WSI_LOG=debug`, `FERRISCOPE_WSI_LOG_FILE`, posés dans l'autorun) :
Wine crée sa swapchain en `R16G16B16A16_SFLOAT` / `PASS_THROUGH_EXT` (image
scRGB linéaire, surface décrite par Wine via `wp_color_management_v1`). La
couche donnait `SRGB_NONLINEAR` au pilote pour toute swapchain, et le WSI
Wayland de NVIDIA décrivait la surface en sRGB par-dessus Wine (depuis 0.5.1,
la dernière description l'emporte) : image linéaire affichée en sRGB.

Correctif : la couche garde le pass-through sur une surface Wayland native
(`driver_colour_space`, test unitaire). Proposé en amont (hgaiser/ferriscope#7),
appliqué en attendant par `dist/install-wsi.sh` depuis
`dist/ferriscope-patches/` (sauté s'il est déjà dans la version de ferriscope).
Validé en direct : couleurs normales, HDR dès la création de la swapchain.
Binaire inchangé depuis ds5.5 (74ae7b91…), couche e7be0141….

## ferriscope 0.6.0 (20/12, v0.22.0-ds5.9)

La PR hgaiser/ferriscope#7 est fusionnée et publiée dans ferriscope 0.6.0, à
l'identique : `dist/ferriscope-patches` et l'ajout dans `dist/install-wsi.sh`
sont retirés (script de nouveau égal à celui de l'amont). Seul changement de
code : `PenEvent::rotation` laissé à `None`, car la rotation envoyée par
Moonlight est la direction de l'inclinaison du stylet, pas sa rotation sur
lui-même. Apports de 0.6.0 sans réglage : presse-papiers commun entre applis
X11 et Wayland, images livrées avant la première fenêtre, mémoire vidéo libérée
en plein écran direct.

Le reste de `upstream/main` (`f803a21`, manettes uhid sans inputtino) n'est pas
repris : pas encore publié, et en conflit avec notre code DualSense.

Tests : 299/300 (`profiles::delete_removes_read_only_folders`, en root, sans
rapport), interface 16/16, ds5-usbip 83/83.

## Manettes uhid de l'amont (20/12, v0.22.0-ds5.10)

Fusion de `f803a21` : inputtino disparaît, l'amont fait ses propres manettes
(DualSense, DualShock 4, Switch Pro, Steam Controller, Xbox) dans
`input/virtual_pad`. Notre DualSense USB est à part, dans `input/usbip_pad.rs`,
avec la même interface (`update` sur un `PadState`) : `gamepad.rs` ne fait que
choisir entre les deux. Elle sert pour tout profil DualSense, donc aussi pour
une manette de type inconnu avec gyroscope (`motion_profile`).

Gardé de notre version : la file de retours non bloquante et sans doublon (avec
en plus les vibrations des gâchettes Xbox) et le suivi des doigts du pavé
tactile. Essai sans client : `moonshine-pad-test --kind dualsense-usb`. Dans
SteamBox, le noyau lit les mêmes valeurs pour les manettes uhid et USB, et la
carte son est là. Essai en vraie session validé, fusionné dans `dualsense`.

## Vibrations perdues après 65 536 paquets (20/12, TASK-021)

FC 27 perdait les vibrations HD après une à deux minutes. Les paquets 0x5601 et
0x5602 partaient en `UnreliableSequenced` : numéro sur 16 bits, remis à zéro
seulement par un paquet fiable du même canal, et le canal 8 n'en a aucun. Après
65 535 paquets (94 s à 700 paquets/s), l'ENet C du client jette tout jusqu'à la
fin de la session. Ils partent maintenant en `Unsequenced` ; le client les
ordonne par le numéro sur 32 bits de leur en-tête. Essai avec l'ENet de
moonlight-common-c, 200 004 paquets : 65 535 reçus avant, tous après.

## Proposer la DualSense en amont (hgaiser/moonshine)

Ouvert le 20/12 : demande hgaiser/moonshine#324 (étape 0), PR #325 (étape 1) et
#326 (étape 2). Les étapes 3 à 5 attendent la réponse de hgaiser. La PR #323
(client Pulse fermé pendant une lecture) est indépendante. Une PR par ligne,
depuis `upstream/main` :

| Étape | Contenu | Source | Dépend de |
|---|---|---|---|
| 0 | Demande de fonction : ce que l'amont accepterait (#324, ouverte) | — | — |
| 1 | Manettes vues dans le bac à sable sans `CONFIG_PROC_CHILDREN` (Unraid) (#325, ouverte) | `ff13dea` | — |
| 2 | Index Pulse propre au micro (sortie absente des réglages de Steam) (#326, ouverte) | `69d2d9c` | — |
| 3 | Crate `ds5-usbip` (environ 4 800 lignes), ou bibliothèque séparée | `ds5-usbip/` | accord sur 0 |
| 4 | Réglage `dualsense = "usbip"`, désactivé par défaut | à réadapter | 3 |
| 5 | Vibrations HD et haut-parleur vers le client (`0x5601`, `0x5602`) | `dualsense_audio.rs` | 4, client compatible |

Points à savoir :
- les messages de l'étape 5 ne sont lus que par notre client
  (`ds5-low-latency`) ; rien de tel trouvé dans moonlight-qt ;
- hgaiser préfère la DualSense en Bluetooth (avis donné sur la PR #215) ;
- l'amont a remplacé inputtino par son propre uhid (`f803a21`) : adaptation faite
  dans ds5.10, base des étapes 3 et 4 ;
- ne pas proposer le dédoublonnage des retours ni le pavé tactile (issus de la
  PR #215) ; correctif VLC (TASK-015) après la PR #313, qui touche au même tampon ;
- licences : Moonshine BSD-2, ds5-usbip MIT ; aucun code GPL.
