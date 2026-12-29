# In Progress

## TASK-023: Passer SteamBox sur le main de hgaiser et valider la DualSense USB
**Priority:** P2 | **Tags:** dualsense, upstream
**Updated:** 2026-12-29 10:21

La DualSense USB est dans le `main` de hgaiser depuis le 2026-12-28 (#347, 5683393). Passer SteamBox dessus et faire les essais qui n'ont pas encore été faits avec la version fusionnée.

### Plan

- **Livré le 2026-12-29** : `main` de hgaiser (5683393) compilé sans modification, 568 tests passent (le seul échec en root passe sans root), release `v0.24.0-ds6` publiée, image SteamBox envoyée par `make push` (`sha256:807048234e0d…`, SteamBox TASK-020).
- **À faire par l'utilisateur** : mettre à jour le conteneur SteamBox dans Unraid. Le binaire 0.24.0 du 27/12, posé à la main, disparaît alors.
- `dualsense` n'est plus à régler : la manette USB est le comportement par défaut (la ligne `dualsense = "usb"` de la configuration en place est inutile, sans effet).
- Client déjà à jour : moonlight-qt ds5.8 installé sur AIBox depuis le 2026-12-28.
- Essais à faire chez l'utilisateur sur AIBox (`wired=true` attendu au journal) : God of War, manette coupée puis rallumée, banc de latence (`ds5-usbip/tests/latency/measure.py`, blocs de 1 ms) ; haut-parleur (`0x5533`/`0x5535`) dans EA Sports FC, puis passer Nonary/moonlight-qt#74 et Nonary/moonlight-common-c#6 de brouillon à prêtes ; facultatif : RIDE 6, F1 25.
- DELOS : essayer sans HDR par le VPN, compléter DELOS-STREAM/DELOS-apple#117 après accord ; haptiques sur Mac à ajouter.
- Ratés PipeWire côté jeu par rafales (~0,2 % des cycles sous GE-Proton) : `pipewire` et `pad-card` sans priorité temps réel, à examiner. Ensuite, comparer ce que la branche `dualsense` a encore en propre avant de l'abandonner.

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
