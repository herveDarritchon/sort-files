//! Analyse des arguments (même syntaxe que `tri_fichiers.sh`).

pub const HELP: &str = r#"Usage : sort-files --source SOURCE [options] --rule CHAINE DOSSIER ...

Parcourt SOURCE récursivement et déplace les fichiers ordinaires vers le
répertoire de la première règle satisfaite. Les liens source ne sont pas suivis.

Options :
  -h, --help                    Afficher cette aide
  -s, --source SOURCE           Répertoire à analyser (obligatoire)
  -d, --destination RACINE      Racine facultative des destinations relatives
  -n, --dry-run                 Simuler sans modifier source ni destination
  -r, --rule CHAINE DOSSIER     CHAINE présente dans le nom OU le texte
      --rule-not CHAINE DOSSIER CHAINE absente du nom ET du texte (si texte)
      --otherwise DOSSIER       Destination des fichiers sans règle satisfaite
  -i, --ignore-case             Ignorer la casse
  -q, --hide-unmatched          Masquer les logs des fichiers non classés
  -p, --dashboard               Progression et bilan par destination, sans logs individuels
      --name-only               Chercher uniquement dans le nom
      --content-only            Chercher uniquement dans le contenu textuel
      --flat                    Ne pas conserver les sous-dossiers de SOURCE

Les chaînes sont littérales (pas des expressions régulières).
DOSSIER peut être absolu ou relatif au dossier courant (ou à --destination).
Les destinations absolues sont indépendantes de --destination.
Les dossiers manquants sont créés seulement lors du déplacement réel.
Par défaut, les sous-dossiers d'origine sont conservés sous DOSSIER.
Sans --otherwise, les fichiers non classés restent en place.
--dashboard compte les fichiers avant le traitement (liste en mémoire).
En mode dashboard, les fichiers non classés ne sont pas listés ;
les erreurs et conflits sont détaillés en fin de bilan (cause, source et cible).
Hors terminal, progression par paliers.
Les fichiers existants ne sont jamais volontairement écrasés.
SOURCE et les dossiers cibles ne doivent pas être imbriqués.
Les contenus binaires (PDF, Office, images, etc.) ne sont pas extraits.
La recherche textuelle porte sur les octets du fichier (littéral).
L'ancienne syntaxe [options] SOURCE DESTINATION reste acceptée.

Exemples :
  sort-files -n -i -q -p --source ~/Downloads \
      --rule 'cof2' ~/Documents/JdR/COF2 \
      --rule 'tor2' ~/Documents/JdR/'The One Ring'/Documents

  sort-files -s ~/Downloads -d ~/Archives --flat \
      -r 'facture' 'Admin/Factures' --otherwise 'A_trier'
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Yes,
    Not,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub pattern: String,
    pub folder: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchMode {
    Both,
    Name,
    Content,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub rules: Vec<Rule>,
    pub otherwise: Option<String>,
    pub source: String,
    pub root: Option<String>,
    pub dry_run: bool,
    pub ignore_case: bool,
    pub flat: bool,
    pub mode: SearchMode,
    pub hide_unmatched: bool,
    pub dashboard: bool,
}

pub enum Parsed {
    Help,
    Run(Box<Config>),
}

pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut rules = Vec::new();
    let mut positional: Vec<String> = Vec::new();
    let (mut dry_run, mut ignore_case, mut flat) = (false, false, false);
    let (mut hide_unmatched, mut dashboard) = (false, false);
    let mut mode = SearchMode::Both;
    let mut otherwise: Option<String> = None;
    let mut source: Option<String> = None;
    let mut root: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-n" | "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "-i" | "--ignore-case" => {
                ignore_case = true;
                i += 1;
            }
            "--flat" => {
                flat = true;
                i += 1;
            }
            "-q" | "--hide-unmatched" => {
                hide_unmatched = true;
                i += 1;
            }
            "-p" | "--dashboard" => {
                dashboard = true;
                i += 1;
            }
            "-s" | "--source" => {
                let v = args.get(i + 1).filter(|v| !v.is_empty());
                let v = v.ok_or_else(|| format!("{arg} attend un répertoire."))?;
                if source.is_some() {
                    return Err("SOURCE indiquée plusieurs fois.".into());
                }
                source = Some(v.clone());
                i += 2;
            }
            "-d" | "--destination" => {
                let v = args.get(i + 1).filter(|v| !v.is_empty());
                let v = v.ok_or_else(|| format!("{arg} attend un répertoire."))?;
                if root.is_some() {
                    return Err("DESTINATION indiquée plusieurs fois.".into());
                }
                root = Some(v.clone());
                i += 2;
            }
            "--name-only" | "--content-only" => {
                let wanted = if arg == "--name-only" {
                    SearchMode::Name
                } else {
                    SearchMode::Content
                };
                if mode != SearchMode::Both && mode != wanted {
                    return Err("Modes de recherche incompatibles.".into());
                }
                mode = wanted;
                i += 1;
            }
            "-r" | "--rule" | "--rule-not" => {
                if args.len() < i + 3 {
                    return Err(format!("{arg} attend une chaîne et un dossier."));
                }
                let (pattern, folder) = (&args[i + 1], &args[i + 2]);
                if pattern.is_empty() {
                    return Err("La chaîne ne doit pas être vide.".into());
                }
                if pattern.contains('\n') {
                    return Err("Les chaînes multilignes ne sont pas prises en charge.".into());
                }
                if folder.is_empty() {
                    return Err("Dossier de règle vide.".into());
                }
                rules.push(Rule {
                    pattern: pattern.clone(),
                    folder: folder.clone(),
                    kind: if arg == "--rule-not" { Kind::Not } else { Kind::Yes },
                });
                i += 3;
            }
            "--otherwise" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| "--otherwise attend un dossier.".to_string())?;
                if v.is_empty() {
                    return Err("Dossier de repli vide.".into());
                }
                otherwise = Some(v.clone());
                i += 2;
            }
            "--" => {
                positional.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ if arg.starts_with('-') => {
                return Err(format!("Option inconnue : {arg} (voir --help)"));
            }
            _ => {
                positional.push(args[i].clone());
                i += 1;
            }
        }
    }

    // Compatibilité avec l'ancienne syntaxe positionnelle.
    if !positional.is_empty() {
        if positional.len() != 2 || source.is_some() || root.is_some() {
            return Err(
                "Utiliser --source (et éventuellement --destination), ou SOURCE DESTINATION."
                    .into(),
            );
        }
        root = positional.pop();
        source = positional.pop();
    }
    let source = source.ok_or_else(|| "Indiquer --source SOURCE (voir --help).".to_string())?;
    if rules.is_empty() && otherwise.is_none() {
        return Err("Indiquer au moins une règle ou --otherwise.".into());
    }
    Ok(Parsed::Run(Box::new(Config {
        rules,
        otherwise,
        source,
        root,
        dry_run,
        ignore_case,
        flat,
        mode,
        hide_unmatched,
        dashboard,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Parsed, String> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    fn cfg(a: &[&str]) -> Config {
        match p(a) {
            Ok(Parsed::Run(c)) => *c,
            _ => panic!("parse failed"),
        }
    }

    #[test]
    fn rules_keep_order_and_kind() {
        let c = cfg(&["-s", "src", "-r", "a", "A", "--rule-not", "b", "B", "-n", "-i"]);
        assert_eq!(c.rules.len(), 2);
        assert_eq!(c.rules[1].kind, Kind::Not);
        assert!(c.dry_run && c.ignore_case);
    }

    #[test]
    fn legacy_positional() {
        let c = cfg(&["--otherwise", "X", "src", "dst"]);
        assert_eq!(c.source, "src");
        assert_eq!(c.root.as_deref(), Some("dst"));
    }

    #[test]
    fn errors() {
        assert!(p(&["-r", "a", "A"]).is_err());
        assert!(p(&["-s", "x"]).is_err());
        assert!(p(&["-s", "x", "-s", "y", "--otherwise", "z"]).is_err());
        assert!(p(&["-s", "x", "--name-only", "--content-only", "--otherwise", "z"]).is_err());
        assert!(p(&["-s", "x", "-r", "", "A"]).is_err());
        assert!(p(&["-s", "x", "--bogus"]).is_err());
        assert!(matches!(p(&["-h"]), Ok(Parsed::Help)));
    }
}
