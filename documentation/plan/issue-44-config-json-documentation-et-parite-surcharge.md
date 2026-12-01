# Implementation plan — Documentation et parité : mode fichier + surcharge CLI

**Issue**: https://github.com/herveDarritchon/sort-files/issues/44 (bloquée par #41, #42, #43 — tous fusionnés dans `main` : PR #45, #46, #47)
**ADR**: aucun
**Likely impacted modules**: `README.md` (§4 ligne `--config`, §4.1), `src/cli.rs` (texte d'aide, tests de parité de surcharge), `src/config_file.rs` (tests README), `tests/config.rs` (aide)

## 1. Objectif
Documenter et verrouiller le fonctionnement « le fichier JSON fournit des valeurs par défaut, la CLI les surcharge » : README (précédence, exemples, limites), aide `--help`, absence de toute mention d'exclusivité, et un test de parité garantissant que **chaque option CLI de tri s'applique réellement en surcharge d'un fichier** (ou est exemptée avec raison).

## 2. Périmètre
### Inclus
- README §4.1 : paragraphe introductif remplacé par une sous-section « Précédence : la ligne de commande surcharge le fichier » (règle, exemples `-n`, `-p`, `--rule`, `undo -n`, ordre des règles CLI avant JSON, cumul des exclusions, limite sur les drapeaux booléens, refus conservés, validations sur le résultat fusionné).
- README §4 : ligne `--config` du tableau reformulée (précédence, lien vers §4.1) ; tableau CLI ↔ JSON complété d'une remarque de surcharge là où elle diffère (`rules`, `exclude`, drapeaux).
- Aide (`NOTES` et doc-comment de `--config`) : texte relu, concis, sans mention d'exclusivité ; test d'aide renforcé.
- Test de parité de surcharge de bout en bout (parse) pour toutes les options de tri, plus exemptions explicites avec raison.
- Test « plus aucune mention d'exclusivité de `--config` » (README §4–4.1, aide, messages).

### Hors périmètre
- Nouveau comportement de surcharge (désactivation d'un drapeau `true` via `--no-xxx`, retrait d'une règle/exclusion du fichier).
- Moteur de tri, `undo.rs`, `clean.rs`, `build_config`, format des clés JSON.
- Refonte des autres sections du README.

## 3. État existant (`origin/main` après #47)
- README §4.1 : paragraphe d'introduction unique, dense (surcharge, drapeaux, règles/exclusions, refus `undo`/`clean`, parité) déjà corrigé minimalement par #41–#43 ; exemples tri/`undo`/`clean` complets, tableau « Correspondance option CLI / clé JSON », « Règles de validation ». Ligne `--config` du tableau §4 : « Les autres options de la ligne de commande surchargent le fichier (voir §4.1) ». Aucun exemple de surcharge ni section dédiée.
- Aide : `NOTES` (`cli.rs` ~l.30-34) décrit déjà la surcharge ; test `help_mentions_config_file_mode` (`tests/config.rs`) vérifie `--config`, `command`, `undo`, `clean` seulement.
- Recherche d'exclusivité : plus aucune occurrence « exclusif / exclusivité / pour l'instant » liée à `--config` dans README, `src`, `tests` (seul `build_config_verbose_and_quiet_are_exclusive`, sans rapport). Le critère « aucun message ni test… » est donc à **verrouiller par un test**, pas à corriger.
- Parité existante : `config_file.rs` (`PARITY`, `EXEMPT`, tests `every_cli_option_has_a_json_key`, `every_parity_key_is_read_by_the_loader`, `no_json_key_without_cli_counterpart`, `undo_and_clean_options_have_a_json_key`, `readme_documents_every_json_key`) ; `cli.rs` : `OVERRIDE_IDS` (18), `MERGE_IDS` (`rule`, `rule_not`, `exclude`), `REFUSED_IDS` (`positional`, `completions`), `JOURNAL_IDS`, garde-fou `every_cli_option_is_classified_for_config`, tests unitaires d'`overlay` / `overlay_journal_command`.
- Lacune : les tests de surcharge actuels agissent sur `overlay` (fonction pure) ; aucun test ne passe, **pour chaque option**, par `parse_from` avec un vrai fichier + argument CLI, donc ne protège contre un id mal câblé (ex. `scalar!`/`flag!` oublié ou id clap renommé).
- `tempfile` est en dev-dependency (utilisable en test unitaire in-crate).

## 4. Décisions d'architecture
- **Test de parité de surcharge** (unitaire in-crate dans `cli.rs`, car pas de crate lib) : table `OVERRIDE_CASES: [(id clap, fichier JSON de base, args CLI, accesseur du résultat)]`. Pour chaque id de `OVERRIDE_IDS` ∪ `MERGE_IDS`, écrire le JSON de base dans un fichier temporaire, appeler `parse_from(["sort-files","--config",f, <args CLI>])` et vérifier que le `Config` obtenu **diffère** de celui du fichier seul (comparaison `Debug`, comme `every_parity_key_is_read_by_the_loader`), et que `parse_from` sans l'option conserve le résultat du fichier. Les cas `undo`/`clean` : une ligne par id de `JOURNAL_IDS` avec `UndoConfig`.
  - Un id de `OVERRIDE_IDS`/`MERGE_IDS` sans ligne dans la table ⇒ échec avec message explicite (« option --x sans test de surcharge : ajouter une ligne à OVERRIDE_CASES ou l'exempter avec raison ») ; liste `OVERRIDE_EXEMPT: [(id, raison)]` pour les cas non testables de bout en bout (ex. `compress`/`keep_originals` si le parse seul suffit, `report`/`journal` si effet de bord…) — à justifier au cas par cas pendant l'implémentation, vide si possible.
  - Aucun code de production ajouté ; réutilise `parse_from`, `OVERRIDE_IDS`, `MERGE_IDS`, `JOURNAL_IDS`.
- **Garde-fou documentation** : test unitaire (comme `readme_documents_every_json_key`) vérifiant que la section §4.1 mentionne chaque option de `OVERRIDE_IDS` ∪ `MERGE_IDS` sous sa forme longue (`--dry-run`, `--rule`…) dans le tableau CLI ↔ JSON, et que ni le README (§4–4.1) ni `NOTES` ne contiennent `exclusif`/`exclusive`/`exclusivité`/`aucune autre option`. Test d'intégration d'aide : `--help` contient « surcharg » et ne contient pas « exclusi ».
- **README** : conserver les exemples et le tableau existants ; extraire le paragraphe dense en : (1) principe, (2) sous-section « Précédence CLI > fichier » (règles numérotées + exemples `sh` : `-n`, `-p`, `--rule urgent Prioritaire`, `--exclude`, `--config undo.json -n`), (3) « Limites » (drapeau qui ne fait qu'activer ; positionnel et `--completions` refusés ; `undo`/`clean` n'acceptent que `--journal`, `-n`, `--format`, `--quiet`), puis exemples JSON et tableau inchangés. Ancre §4.1 conservée (liens existants).
- **Aide** : ajuster `NOTES` seulement si le test montre une formulation à corriger (la surcharge y est déjà décrite).
- Pas de nouvelle dépendance ; pas de changement de comportement.

## 5. Plan de travail
1. Vérifier les mentions d'exclusivité (grep README, `cli.rs`, `tests`) et noter le résultat (déjà propre sur `main`).
2. `cli.rs` (module `tests`) : table `OVERRIDE_CASES` + `OVERRIDE_EXEMPT`, test de couverture (tout id de `OVERRIDE_IDS`/`MERGE_IDS`/`JOURNAL_IDS` a une ligne ou une exemption), test d'effet de surcharge via `parse_from` + fichier temporaire.
3. Prouver une fois que le test échoue (retirer temporairement une ligne ou un `scalar!`), annuler sans commit.
4. README : restructurer §4.1 (précédence, exemples, limites), reformuler la ligne `--config` du tableau §4, compléter le tableau CLI ↔ JSON.
5. Tests de documentation : README ↔ options surchargeables ; absence d'exclusivité (README + aide) ; aide mentionnant la surcharge.
6. Ajuster `NOTES` / doc-comment de `--config` si besoin.
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `README.md`
- `src/cli.rs` (tests ; éventuel ajustement du texte d'aide)
- `src/config_file.rs` (test README, si placé avec les tests de parité existants)
- `tests/config.rs` (test d'aide)

## 7. Tests attendus
- Surcharge pour chaque option de tri (`OVERRIDE_IDS` ∪ `MERGE_IDS`) : le résultat fusionné diffère du fichier seul ; sans l'option, valeur du fichier conservée.
- `undo`/`clean` : chaque id de `JOURNAL_IDS` surcharge ; une option de tri est refusée (déjà couvert, non dupliqué).
- Garde-fou : option non classée / sans test / sans exemption ⇒ échec explicite.
- README : chaque option surchargeable citée dans §4.1 ; aucune formule d'exclusivité.
- Aide : mentionne la surcharge, aucune exclusivité.
- Non-régression : toutes les suites existantes vertes.

## 8. Risques et mitigations
- **Test de surcharge trop couplé au `Debug` de `Config`** → comparer le résultat fusionné au fichier seul (différence), pas des valeurs précises ; messages d'échec explicites.
- **Options à effet de bord** (`report`, `journal`, `compress` sans outils) → le test s'arrête au parse (`parse_from`), aucune exécution ; pas besoin de `cwebp`/`ffmpeg`.
- **README fragile** → ne vérifier que la présence de motifs (`--dry-run`…), pas la mise en forme ; ancre §4.1 inchangée.
- **Sur-documentation** → rester factuel, pas de refonte hors §4/§4.1.
- **Critère « exclusivité » déjà satisfait** → le verrouiller par test plutôt que d'inventer des corrections.

## 9. Stop criteria
- Un test de parité révèle une option CLI qui ne surcharge pas réellement le fichier → s'arrêter et rapporter (bug de #41–#43), ne pas le masquer par une exemption.
- Besoin de modifier `build_config`, le moteur, `undo.rs`/`clean.rs` ou d'ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
