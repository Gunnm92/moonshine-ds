# In Progress

## TASK-012: Wine en Wayland natif sous ferriscope : couleurs criardes et HDR jamais activé
**Priority:** P3 | **Tags:** ferriscope, wayland, hdr, couleurs
**Updated:** 2026-12-07 18:16

Constaté le 07/12 dans SteamBox (ds5.5, ferriscope 0.5.1, appli « Steam Big Picture », session HDR, NVIDIA 620), sur FC 27 (proton-cachyos 11 via wsquashfs-launcher/umu), en changeant une seule variable à la fois dans l'autorun :

| Mode | HDR (Moonshine) | Couleurs |
|---|---|---|
| Wayland natif (`PROTON_ENABLE_WAYLAND=1`), `DXVK_HDR=1` | jamais de `Content switched to HDR` | criardes |
| Wayland natif, `DXVK_HDR=0` | — | criardes |
| X11 (`winex11.drv`), `DXVK_HDR=0` | — | normales |
| X11, `DXVK_HDR=1` | HDR (scRGB → BT.2020/PQ) | normales |

Plus de crash en Wayland natif (TASK-010). Ni le jeu, ni le HDR, ni OptiScaler (injecté dans tous les cas via `_defaults.autorun`) ne sont en cause.

**Pistes :**
- `colour_management.rs` ne convertit rien pour une surface SDR : plutôt un format de swapchain encodé deux fois en sRGB, entre la couche WSI de ferriscope (qui présente toute swapchain au pilote en sRGB-nonlinear) et le WSI Wayland NVIDIA ;
- HDR : vérifier si la couche WSI rapporte l'espace de couleurs (`swapchain_feedback`) pour une surface Wayland native, et quelle description `wp_color_management` l'emporte (pilote ou Wine) ;
- journaux `MOONSHINE_LOG=info,ferriscope=debug` pendant une partie en Wayland natif (coupe la session) ;
- essayer un autre jeu en Wayland natif pour savoir si c'est général ;
- signaler à hgaiser/ferriscope avec ces éléments.

Contournement : rester en X11 (défaut de l'appli « Steam Big Picture », `winewayland.drv=d`).

### Plan

**Cause trouvée le 07/12** (journal `FERRISCOPE_WSI_LOG=debug` via l'autorun, sans relancer Moonshine) : en Wayland natif, Wine crée sa swapchain en `R16G16B16A16_SFLOAT` / `PASS_THROUGH_EXT` (image scRGB linéaire, surface décrite par Wine lui-même via `wp_color_management_v1`). La couche WSI ferriscope force `SRGB_NONLINEAR` au pilote (`create_swapchain`, `DRIVER_COLOUR_SPACE`) ; le WSI Wayland NVIDIA décrit alors la surface en sRGB par-dessus Wine (la dernière description l'emporte depuis 0.5.1) : image linéaire affichée en sRGB (couleurs criardes), jamais de HDR. Probablement aussi l'origine du double objet de ferriscope#6.

**Correctif** : `driver_colour_space()` dans `ferriscope-wsi/src/colour.rs` garde `PASS_THROUGH_EXT` sur une surface Wayland native (test `pass_through_stays_only_on_native_wayland`, 51/51, fmt OK). Commit a9ae5cb sur la branche locale `pass-through-wayland` de `/config/workspace/ferriscope-patch` (base v0.5.1).

**Validé en direct** : FC 27 en Wayland natif, couleurs normales, `Content switched to HDR` dès la création de la swapchain. `.so` corrigée installée à la main dans SteamBox (0.5.1 d'origine en `libferriscope_wsi.so.051`).

Reste : proposer en amont (hgaiser/ferriscope) ; décider si la couche corrigée part dans une release moonshine-ds ; remettre l'autorun de FC 27 (`autorun.cmd.avant-task012`).

---
