# Backlog

## TASK-014: Son de Steam Big Picture intermittent (rien / très bas) dans SteamBox
**Priority:** P3 | **Tags:** audio
**Updated:** 2026-12-07 21:35

Constaté le 07/12 dans SteamBox (ds5.6), client Moonlight en 7.1 (mask 0x63f) : sur 6 lancements de Steam Big Picture, 2 sans son, 1 très bas, 3 normaux ; sans lien avec le lanceur (moonshine-app.sh ou commande directe) ni avec l'ordre d'arrivée du sink DualSense (réfuté). L'utilisateur pense à un concours de circonstances ; aucun souci en 7.1 ensuite.

Pistes notées :
- essai 3 : reconnexion Moonlight (RTSP à 21:27:52Z) avec reprise de la vidéo mais aucun « Starting audio stream » ;
- le serveur Pulse acquitte `Subscribe` sans jamais émettre d'événement : un client (Steam) ne voit pas un sink ajouté après coup (DualSense USB/IP) ;
- `pactl list sink-inputs` ne montre que les flux du client lui-même : pas d'outil pour voir les flux d'une appli de l'extérieur.

À reprendre seulement si ça se reproduit.

---
## TASK-006: Monitoring de la DualSense dans le panneau web
**Priority:** P2 | **Tags:** dualsense, web
**Updated:** 2026-12-06 04:45

Idée du 05/12, reprise de la page « DualSense » de sunshine-ds : état en direct de chaque manette USB/IP (emplacement vhci, carte son, flux haptique/haut-parleur actif, débit, derniers retours), pour voir d'un coup d'œil si tout passe.

Nommer l'emplacement « Emplacement USB (vhci) » et non « port » (pris pour un port réseau).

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
