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
| libvirtualhid `UsbipGamepad` + ds5-usbip | Phases 1-2 (interface C de ds5-usbip, appelée depuis Rust) |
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

## Phase 1 — Interface C de ds5-usbip et crate Rust

1. Dans **ds5-usbip** : une interface C stable (`ds5usbip.h`, `extern "C"`)
   au-dessus de `src/usbip/` : créer la manette, l'attacher à un port vhci
   libre, envoyer un rapport d'entrée, rappels pour les rapports de sortie
   (vibrations, gâchettes, LED) et pour le PCM (blocs de 1 ms), détacher.
   Tests dans ds5-usbip.
2. Dans **moonshine-ds** : une crate `ds5-usbip-sys` (compilée avec `cc`
   depuis un sous-module ou une archive de ds5-usbip) et une enveloppe Rust
   sûre (`Drop` détache).

Validation : un exemple Rust crée la DualSense USB/IP dans un conteneur avec
`vhci_hcd.0` ; `lsusb`, `hidraw` et la carte son apparaissent, puis
disparaissent à la fermeture.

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

## État

- [x] Fork créé (01/12) : `Gunnm92/moonshine-ds`, `upstream` = hgaiser/moonshine.
- [ ] Phase 0
