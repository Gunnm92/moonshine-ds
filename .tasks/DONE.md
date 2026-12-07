# Done

## TASK-008: Steam n'affiche que « Moonshine microphone » dans ses sorties audio
**Priority:** P2 | **Tags:** audio, steam, bug
**Updated:** 2026-12-07 17:27

Constaté le 06/12 dans SteamBox (appli « Steam Big Picture »). Dans les paramètres son de Steam, la liste des sorties ne propose que « Moonshine microphone ». La sortie 5.1 « Moonshine virtual output » (`moonshine`) n'y figure pas. L'utilisateur l'y voyait auparavant avec Moonshine.

**Ce qui marche quand même :** le son. Les jeux sortent sur la sortie par défaut `moonshine`. La chaîne 5.1 a été vérifiée de bout en bout le 06/12, canal par canal, jusqu'à la HDMI d'aibox.

**Déjà écarté :**
- la ds5.4 : même résultat en ds5.3, archive de la release remise en place pour le test. La réponse NoEntity à `SendObjectMessage` (commit amont f28297e) n'est donc pas en cause ;
- aibox (client) : la liste vient du serveur Pulse de Moonshine, que Steam voit seul depuis le runtime privé du bac à sable.

**Pistes :**
- journaliser en debug les commandes Pulse que Steam envoie à l'ouverture des paramètres son (`GetSinkInfoList`, `GetCardInfoList`, `SendObjectMessage` et leurs chemins, `Subscribe`) ;
- comparer les propriétés de la sortie virtuelle (`new_dummy` : pas de `device.class`, `device.api`, ni de carte) avec celles de la sortie DualSense, plus complètes ;
- Steam lit-il les cartes (`GetCardInfoList`) plutôt que les sorties ? Moonshine n'en annonce peut-être aucune ;
- `systemaudiomanager.txt` de Steam indique toujours le gestionnaire « default » ;
- retrouver quand l'affichage marchait : avant le runtime privé de la ds5.3, Steam voyait le PipeWire du conteneur.

### Plan

Corrigé le 07/12 (commit 69d2d9c, ds5.5) : le micro et la sortie principale avaient tous deux l'index Pulse 1 ; Steam, qui suppose la numérotation unique de PipeWire, les rangeait sous le même id (1048577) et le micro écrasait la sortie. Le micro passe à l'index 2 (`SINK_INDEX`/`SOURCE_INDEX`, test `sinks_and_the_microphone_have_distinct_indices`). Validé en direct : Steam voit 1048577 (sortie), 1048578 (micro), 1048592 (DualSense) ; la sortie « moonshine » apparaît en 5.1 ou 7.1 selon l'option. Bug aussi dans l'amont (8e3d0e7) : à proposer à hgaiser/moonshine.

---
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
