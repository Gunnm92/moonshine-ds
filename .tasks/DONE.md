# Done

## TASK-007: v0.21.0-ds5.4 à valider dans SteamBox
**Priority:** P1 | **Tags:** validation, release
**Updated:** 2026-12-07 00:04

Release du 04/12 : fusion de Moonshine v0.21.0 (pyrowave dans le navigateur, ferriscope v0.4.0, scanner Epic). Tests unitaires OK, pas encore essayée en direct.

Après le prochain `make push` de SteamBox, vérifier stream Moonlight, son et DualSense. Binaire ds5.3 gardé dans `target-out/` pour revenir en arrière.

Détails, mesures et pièges Docker : `docs/plan.md`.

### Plan

Validée en direct le 07/12 dans SteamBox : stream Moonlight, son 5.1 et DualSense sans souci particulier. Restent à part : la liste des sorties dans Steam (TASK-008, pareil en ds5.3) et ferriscope (TASK-010/011). Attention : `target-out/moonshine` n'est pas la ds5.3, il faut prendre l'archive de la release pour revenir en arrière.

---
