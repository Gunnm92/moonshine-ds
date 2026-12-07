# Done

## TASK-003: Avertissement « Sleep inhibit » à chaque démarrage
**Priority:** P4 | **Tags:** bug
**Updated:** 2026-12-07 17:18

Mineur. L'avertissement « Sleep inhibit » (`ServiceUnknown` sur `org.freedesktop.login1`, avec le conseil « groupe moonshine ») revient à chaque démarrage. `check_inhibit` (`src/healthcheck.rs`) interroge logind sans regarder `inhibit_sleep = false`. Or il n'y a pas de logind dans l'image SteamBox, exprès. Sans effet sur le streaming.

**Correctif :** ne lancer ce contrôle que si `inhibit_sleep` vaut `true`, à mettre dans la prochaine release.

### Plan

Fait le 07/12 dans la ds5.5 (commit 2daba44) : `run_healthcheck` n'appelle `check_inhibit` que si la config est absente ou si `inhibit_sleep = true`.

---
## TASK-007: v0.21.0-ds5.4 à valider dans SteamBox
**Priority:** P1 | **Tags:** validation, release
**Updated:** 2026-12-07 00:04

Release du 04/12 : fusion de Moonshine v0.21.0 (pyrowave dans le navigateur, ferriscope v0.4.0, scanner Epic). Tests unitaires OK, pas encore essayée en direct.

Après le prochain `make push` de SteamBox, vérifier stream Moonlight, son et DualSense. Binaire ds5.3 gardé dans `target-out/` pour revenir en arrière.

Détails, mesures et pièges Docker : `docs/plan.md`.

### Plan

Validée en direct le 07/12 dans SteamBox : stream Moonlight, son 5.1 et DualSense sans souci particulier. Restent à part : la liste des sorties dans Steam (TASK-008, pareil en ds5.3) et ferriscope (TASK-010/011). Attention : `target-out/moonshine` n'est pas la ds5.3, il faut prendre l'archive de la release pour revenir en arrière.

---
