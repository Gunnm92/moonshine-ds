# Rejected

## TASK-009: Ouverture des sous-fenêtres de Steam dans une session Moonshine
**Priority:** P2 | **Tags:** steam, bug, compositeur
**Updated:** 2026-12-06 23:04

Signalé le 06/12 : la page des propriétés de Steam (roue sur la page d'un jeu) apparaît un instant puis disparaît.

**Cause trouvée le 06/12 : Decky Loader, pas Moonshine.** Même résultat dans « Steam Big Picture » et dans « Mode SteamOS (Gamescope) ». Decky coupé (`s6-svc -d svc-decky-loader`, puis Steam relancé), la page reste ouverte. Suite dans le TaskPlanner de SteamBox (plugin Decky à identifier).

Rien à corriger dans moonshine-ds.

---
