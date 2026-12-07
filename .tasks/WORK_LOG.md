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
