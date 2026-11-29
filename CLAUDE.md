# sort-files

## Planning
- planning.root: `documentation/plan`
- planning.path_strategy: flat (no domain subfolders; single-domain CLI tool)
- planning.filename_strategy: `issue-<n>-<kebab-case-title>.md`
- artifact_language: français

## Validation avant commit
- Avant tout commit (ou fin d'un développement), lancer `./scripts/check.sh` (build, `cargo test`, `cargo fmt --check`, `cargo clippy -D warnings`, comme la CI).
- Ne committer que si le script passe ; sinon corriger d'abord et rapporter l'échec.
- Les scénarios `--compress` sont ignorés (`SKIP`) sans `cwebp`/`ffmpeg` : les installer pour les exécuter (`brew install webp ffmpeg`).
