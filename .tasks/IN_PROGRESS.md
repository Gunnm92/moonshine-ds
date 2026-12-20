# In Progress

## TASK-020: Adapter la DualSense USB aux manettes uhid de l'amont (virtual_pad)
**Priority:** P2
**Updated:** 2026-12-20 11:18

Reprendre f803a21 (hgaiser : inputtino remplacé par des manettes uhid, module `virtual_pad`) dans une branche à part, `virtual-pad`, issue de `dualsense`. La DualSense USB (ds5-usbip) doit rester disponible à côté des manettes uhid. Pas de PR ni de release avant accord. Prépare l'étape 3 de hgaiser/moonshine#324.

### Plan

Code fait le 20/12 dans la branche `virtual-pad` (fusion de f803a21) :
- `input/usbip_pad.rs` : DualSense USB avec la même interface que `VirtualPad` ; `gamepad.rs` proche de l'amont ; repli sur uhid conservé.
- `feedback.rs` : notre file non bloquante, plus les vibrations des gâchettes Xbox ; suivi des doigts du pavé tactile conservé ; inputtino retiré.
- `moonshine-pad-test --kind dualsense-usb` ajouté.
- Vérifié : clippy, fmt, tests ; dans SteamBox, mêmes valeurs lues par le noyau pour les manettes uhid et USB, carte son présente.

Reste : essai en vraie session (jeu, vibrations HD, pavé tactile, Steam), puis décider de la fusion dans `dualsense`.

---
## TASK-017: Proposer le support DualSense en amont (hgaiser/moonshine)
**Priority:** P3 | **Tags:** dualsense, upstream
**Updated:** 2026-12-20 11:08

Découpage en étapes 0 à 5, sources et points bloquants : `docs/plan.md`, section « Proposer la DualSense en amont ».

Ouvert le 20/12 : demande hgaiser/moonshine#324 (étape 0), PR #325 (étape 1, `CONFIG_PROC_CHILDREN`) et #326 (étape 2, index du micro), rattachées à #324.

### Plan

- Fait : #324, #325 et #326 ouvertes ; tests, fmt, clippy et doc passés en conteneur Arch.
- Fait : points de clippy du code DualSense corrigés (TASK-019).
- En attente de la réponse de hgaiser avant les étapes 3 à 5 (crate `ds5-usbip`, réglage, vibrations HD).
- Avant l'étape 3 : adapter le code DualSense à `virtual_pad` (`f803a21`).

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
