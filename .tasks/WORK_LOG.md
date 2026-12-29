# Work Log

Top-level trace of completed work and key decisions. One entry per task moved to Done — newest at top. Keep entries short (3–5 lines); detailed steps stay in each task's `### Plan` in `DONE.md`.

**Entry template** (insert after this header, before existing entries):

```markdown
## TASK-### — YYYY-MM-DD
**What:** One-line summary of what was delivered.
**Decisions:** Key choices made and why (skip if none).
**Outcome:** Result or follow-ups (skip if obvious from What).

---
```

## TASK-026, TASK-022, TASK-017 — 2026-12-29
**What:** La DualSense USB est dans le `main` de hgaiser (hgaiser/moonshine#347, fusionnée le 2026-12-28) ; toutes nos PR Moonshine sont traitées.
**Decisions:** Manette USB par défaut, mais seulement pour les clients à haptiques HD : sinon God of War ne vibre pas du tout.
**Outcome:** Version fusionnée pas encore essayée en jeu chez nous ; SteamBox et essais restants dans TASK-023.

---

## TASK-025 — 2026-12-23
**What:** Quatre correctifs utiles en conteneur proposés à hgaiser et fusionnés le jour même (#337 à #340).
**Decisions:** Une petite PR générale par correctif, sans parler de prise en charge de Docker (Dockerfile refusé en #88).
**Outcome:** hgaiser a limité #340 aux noyaux sans CUSE et aux manettes virtuelles ; à reprendre dans `dualsense-pipewire`.

---

## TASK-024 — 2026-12-23
**What:** `dualsense-pipewire` reprend le `main` de hgaiser (b0cda28) et les correctifs de conteneur du fork ; poussée sur `origin`, installée dans SteamBox.
**Decisions:** Manette USB déclarée avant l'attache, car l'amont ne regarde chaque nœud qu'une fois prêt. Haptiques toujours en 1 ms.
**Outcome:** Manette, reconnexion en jeu et redémarrage depuis le panneau validés dans SteamBox. Vibrations HD à tester chez l'utilisateur (TASK-023).

---

## TASK-021 — 2026-12-20
**What:** Les vibrations HD ne s'arrêtent plus après 65 536 paquets (FC 27, environ 1 min 30) ; publié en ds5.11.
**Decisions:** Envoi ENet `Unsequenced` : le client ordonne déjà par un numéro sur 32 bits, rien à changer chez lui.
**Outcome:** Essai réel validé sur FC 27.

---

## TASK-020 — 2026-12-20
**What:** Manettes uhid de l'amont (f803a21) fusionnées, DualSense USB à part dans `input/usbip_pad.rs` ; publié en ds5.10.
**Decisions:** Même interface que `VirtualPad` pour rester proche de l'amont ; notre file de retours non bloquante est gardée.
**Outcome:** Essai réel validé. Prêt pour l'étape 3 de hgaiser/moonshine#324.

---

## TASK-019 — 2026-12-20
**What:** Les 8 points de clippy du code DualSense sont corrigés, sans changement de comportement.
**Outcome:** clippy passe sur tout le workspace ; pas de nouvelle release nécessaire.

---

## TASK-018 — 2026-12-20
**What:** ferriscope 0.6.0 : notre correctif WSI (hgaiser/ferriscope#7) vient de l'amont, correctif local retiré.
**Decisions:** rotation du stylet laissée vide (Moonlight ne l'envoie pas) ; manettes uhid de l'amont (`f803a21`) pas reprises.
**Outcome:** v0.22.0-ds5.9 publiée et installée dans SteamBox ; essai en session à faire. Même jour : #324, #325, #326 ouvertes (TASK-017).

---

## TASK-016 — 2026-12-20
**What:** Un client Pulse qui ferme pendant une lecture ne fait plus boucler le serveur de son (son figé, arrêt de Moonshine après 10 s).
**Outcome:** v0.22.0-ds5.8 publiée et installée dans SteamBox. Proposé en amont : hgaiser/moonshine#323.

---

## TASK-015 — 2026-12-20
**What:** Les flux Pulse créés par l'API étendue (VLC, vidéos d'EmulationStation) ont du son.
**Decisions:** channel_map lu dans le format ; max_length par défaut porté à 2 s, cible plafonnée à 200 ms.
**Outcome:** Validé dans SteamBox par Moonlight. Reste à publier la release.

---

## TASK-005 — 2026-12-07
**What:** Le haut-parleur de la DualSense fonctionne dans Longshot depuis le correctif du jeu.
**Outcome:** Le problème venait du jeu (`hos_sdl_pad_audio_endpoint` renvoyait -1 sous Linux), rien à changer dans Moonshine.

---

## TASK-002 — 2026-12-07
**What:** Validation en jeu terminée par l'utilisateur (F1 25, God of War, RIDE 6, Steam Input, HDR, latence, bips).
**Outcome:** Reste le retard des retours haptiques quand il y a beaucoup d'effets, suivi dans TASK-013. TASK-001 abandonnée : sunshine-ds n'est plus maintenu.

---

## TASK-012 — 2026-12-07
**What:** Couleurs et HDR corrects pour Wine en Wayland natif : la couche WSI garde le pass-through (v0.22.0-ds5.6).
**Decisions:** Patch appliqué par `dist/install-wsi.sh` en attendant hgaiser/ferriscope#7.
**Outcome:** SteamBox passe les jeux Steam en Wayland natif par défaut.

---

## TASK-010 — 2026-12-07
**What:** Crash `wp_color_manager_v1` de Wine en Wayland natif corrigé par ferriscope 0.5.1, validé sur FC 27.
**Outcome:** Couleurs criardes et HDR inactif en Wayland natif (X11 OK) : TASK-012.

---

## TASK-011 — 2026-12-07
**What:** Release v0.22.0-ds5.5 : Moonshine v0.22.0 (ferriscope 0.5.1, overlay mangoapp) + index du micro + Sleep inhibit.
**Outcome:** Installée à la main dans SteamBox (anciens en `.ds54`) ; mangoapp à ajouter à l'image, TASK-010 à vérifier en jeu.

---

## TASK-008 — 2026-12-07
**What:** La sortie « moonshine » réapparaît dans les paramètres son de Steam (5.1/7.1 selon l'option).
**Decisions:** Micro à l'index Pulse 2 : Steam range sorties et sources par index, comme sous PipeWire.
**Outcome:** Validé en direct ; bug aussi dans l'amont, à proposer.

---

## TASK-003 — 2026-12-07
**What:** Le contrôle « Sleep inhibit » ne tourne plus quand `inhibit_sleep = false` (ds5.5).

---

## TASK-007 — 2026-12-07
**What:** v0.21.0-ds5.4 validée en jeu dans SteamBox (stream, son 5.1, DualSense).
**Outcome:** Liste des sorties dans Steam suivie à part (TASK-008).

---
