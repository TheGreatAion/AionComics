//! A single, read-only interpretation of the walk for both preview and scanning.
//! Paths are always relative to the root. Roles change membership, never file locations.
use super::*;
use crate::intake::{norm, says_nothing, series_key};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

pub const SETTING: &str = "folder_roles";

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Library,
    Group,
    Series,
    Section,
    Ignore,
}

#[derive(Default, Clone, Debug, Deserialize, Serialize, Hash)]
#[serde(transparent)]
pub struct Rules(pub BTreeMap<String, Role>);

impl Rules {
    pub fn read(conn: &Connection) -> Result<Option<Self>> {
        crate::db::get_setting(conn, SETTING)?.map(|v| Ok(serde_json::from_str(&v)?)).transpose()
    }

    pub fn ignored(&self, path: &str) -> bool {
        let mut part = path;
        loop {
            if self.0.get(part) == Some(&Role::Ignore) {
                return true;
            }
            let Some((up, _)) = part.rsplit_once('/') else { return false };
            part = up;
        }
    }

    pub fn save(&self, conn: &Connection) -> Result<()> {
        for path in self.0.keys() {
            crate::files::rel_ok(path)?;
            anyhow::ensure!(!path.split('/').any(not_comics), "Choose a folder inside the comics folder.");
        }
        crate::db::set_setting(conn, SETTING, &serde_json::to_string(self)?)
    }
}

#[derive(Default)]
struct Node {
    children: BTreeMap<String, Node>,
    files: Vec<Raw>,
    count: usize,
    role: Option<Role>,
    suggestion: Option<String>,
    name: Option<String>,
}

#[derive(Clone, Serialize, Hash)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    path: String,
    role: Role,
    books: usize,
    suggestion: Option<String>,
    pages: bool,
}

#[derive(Default)]
pub(super) struct Plan {
    pub found: Vec<Found>,
    pub empties: Vec<String>,
    folders: Vec<Folder>,
    ignored: usize,
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}

pub(crate) fn section(name: &str) -> bool {
    says_nothing(name) || section_label(&label(name))
}

fn label(name: &str) -> String {
    // A whole label can be in parentheses, e.g. "(Maximum Colour Edition)".
    norm(name.strip_prefix('(').and_then(|s| s.strip_suffix(')')).unwrap_or(name))
}

fn section_label(label: &str) -> bool {
    static ANNIVERSARY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\d+(?:st|nd|rd|th) )?anniversary edition$").unwrap());
    crate::editions::named_folder(label).is_some()
        || ANNIVERSARY.is_match(label)
        || matches!(
            label,
            "compendium"
                | "compendiums"
                | "companion"
                | "companions"
                | "variant covers"
                | "variants"
                | "spin offs"
                | "spinoffs"
                | "selected scripts"
                | "complete short stories"
                | "sourcebook collection"
                | "universe compendium"
                | "ultimate collection"
                | "epic collection"
                | "perfect edition"
                | "facsimile edition"
                | "chronological edition"
                | "maximum colour edition"
                | "maximum color edition"
                | "deluxe"
                | "deluxe edition"
                | "deluxe editions"
                | "hardcovers"
                | "collections"
                | "colored"
                | "coloured"
                | "digital colored"
                | "digital coloured"
                | "full color"
                | "fan translation"
                | "remastered"
                | "extras"
        )
}

fn section_of(parent: &str, name: &str) -> bool {
    // A release date following an issue range dates the files. A bare year
    // after the title can identify a distinct run and needs review.
    static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\[(]#?\d+\s*[-–]\s*#?\d+[\])]").unwrap());
    if says_nothing(name) {
        return true;
    }
    let key = label(name);
    if let Some(year) = YEAR.find(name)
        && !RANGE.find(name).is_some_and(|range| range.end() <= year.start())
    {
        return false;
    }
    if section_label(&key) {
        return true;
    }
    let Some(tail) = key.strip_prefix(parent) else { return false };
    if tail.is_empty() || VOLUME.find(tail).is_some_and(|v| v.start() == 0 && v.end() == tail.len()) {
        return RANGE.is_match(name);
    }
    tail.strip_prefix(' ').is_some_and(section_label)
}

// Numbering is evidence across siblings, never in a single title like "100 Bullets".
// Allow a final unnumbered arc or a second translation alongside a longer sequence.
fn ordered_parts(parent: &str, names: &[&String], children: &BTreeMap<String, Node>) -> bool {
    static ARC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([0-9]{1,3})\s*[-–.:]\s*\S").unwrap());
    static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:part|arc|book) ([0-9]{1,3})\b").unwrap());
    if names.len() < 2 {
        return false;
    }
    let mut numbers = BTreeSet::new();
    let mut extra = None;
    for name in names {
        let key = norm(name);
        let tail = key.strip_prefix(parent).and_then(|s| s.strip_prefix(' ')).unwrap_or(&key);
        if let Some(c) = PART.captures(tail).or_else(|| ARC.captures(name)) {
            if !numbers.insert(c[1].parse::<u16>().unwrap()) {
                return false;
            }
        } else if extra.replace(*name).is_some() {
            return false;
        }
    }
    let count = numbers.len();
    if !numbers.into_iter().eq(1..=count as u16) {
        return false;
    }
    let Some(extra) = extra else { return true };
    // Don't absorb an unrelated title just because its neighbors are numbered.
    let key = norm(extra);
    count >= 3
        && (!children[extra].children.is_empty()
            || names
                .iter()
                .any(|n| *n != extra && norm(n).split_whitespace().any(|w| w.len() >= 4 && key.split_whitespace().any(|word| word == w))))
}

fn grouping(name: &str) -> bool {
    matches!(norm(name).as_str(), "completed" | "complete" | "ongoing" | "finished" | "on hiatus" | "in progress" | "to read" | "unread")
}

impl Node {
    fn insert(&mut self, book: Raw) {
        let mut node = self;
        node.count += 1;
        for part in &book.parts[..book.parts.len() - 1] {
            node = node.children.entry(part.clone()).or_default();
            node.count += 1;
        }
        node.files.push(book);
    }

    // Look at siblings together. Once a series is chosen its descendants are
    // sections, unless a more specific rule starts another series or library.
    fn classify(&mut self, path: &str, in_series: bool, layout: Layout, rules: &Rules, previous: &HashSet<String>) {
        for (name, child) in &mut self.children {
            let rel = join(path, name);
            let explicit = rules.0.get(&rel).copied().filter(|role| *role != Role::Section || in_series);
            let forced = match (path.is_empty(), layout) {
                (true, Layout::Libraries) => Some(Role::Library),
                (true, Layout::Series) => Some(Role::Series),
                _ => None,
            };
            let role = if let Some(role) = explicit.or(forced) {
                role
            } else if in_series {
                Role::Section
            } else if child.count == 0 {
                Role::Library
            } else {
                let parent = norm(name);
                let mut has_sections = false;
                let mut forced_child = false;
                let mut named = Vec::new();
                for n in child.children.keys() {
                    match rules.0.get(&join(&rel, n)) {
                        Some(Role::Ignore) => continue,
                        Some(Role::Section) => has_sections = true,
                        Some(_) => {
                            forced_child = true;
                            named.push(n);
                        }
                        None if section_of(&parent, n) => has_sections = true,
                        None => named.push(n),
                    }
                }
                let loose: Vec<_> = child.files.iter().map(|f| f.parts.last().unwrap().as_str()).collect();
                let fits = top_series(name, &Top { loose, subs: vec![] }, Layout::Auto, true);
                if has_sections && named.is_empty() {
                    Role::Series
                } else if path.is_empty() {
                    if !named.is_empty() || !child.children.is_empty() {
                        Role::Library
                    } else if let Some(title) = fits {
                        child.name = Some(title);
                        Role::Series
                    } else {
                        Role::Library
                    }
                } else if grouping(name) && (!named.is_empty() || fits.is_none()) {
                    Role::Group
                } else if named.is_empty() {
                    Role::Series
                } else {
                    let runs = named.iter().any(|n| year_for(n).is_some());
                    let deeper = named.iter().any(|n| child.children[*n].children.keys().any(|sub| !section(sub)));
                    let ordered = !runs
                        && !deeper
                        && !forced_child
                        && ordered_parts(&parent, &named, &child.children)
                        && !named.iter().any(|n| previous.contains(&join(&rel, n)));
                    let together = !runs && !deeper && (ordered || previous.contains(&rel) || !child.files.is_empty());
                    // One extra folder alongside the series' own books is common.
                    // Ask when there are competing titles or signs of another run.
                    if forced_child {
                        named.retain(|n| !rules.0.contains_key(&join(&rel, n)));
                    }
                    if !ordered && !named.is_empty() && (!together || named.len() > 1 || child.files.is_empty()) {
                        let sample = named.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
                        child.suggestion = Some(format!("Keep {sample} together as one series or show separate series."));
                    }
                    if together { Role::Series } else { Role::Group }
                }
            };
            child.role = Some(role);
            if role != Role::Ignore {
                child.classify(&rel, matches!(role, Role::Series | Role::Section), layout, rules, previous);
            }
        }
    }

    fn collect(self, path: &str, home: &str, library: Option<&str>, series: Option<(&str, &str)>, plan: &mut Plan) {
        let mut beside = HashMap::new();
        let mut ambiguous = HashSet::new();
        for (folder, child) in &self.children {
            if child.role != Some(Role::Series) {
                continue;
            }
            let title = child.name.as_deref().unwrap_or(folder.trim());
            let target = (title.to_string(), join(path, folder));
            for key in [series_key(folder), series_key(title), norm(folder), norm(title)] {
                if beside.insert(key.clone(), target.clone()).is_some_and(|old| old != target) {
                    ambiguous.insert(key);
                }
            }
        }
        beside.retain(|k, _| !ambiguous.contains(k));
        let loose = if series.is_none() {
            let names: Vec<_> = self.files.iter().map(|f| f.parts.last().unwrap().as_str()).collect();
            group_loose(path, &names, &beside, true)
        } else {
            HashMap::new()
        };
        for book in self.files {
            let file_name = book.parts.last().unwrap().clone();
            let rel = book.parts.join("/");
            let (title, series_rel, section) = match series {
                Some((title, base)) => {
                    (title.to_string(), base.to_string(), path[base.len()..].trim_start_matches('/').replace('/', " / "))
                }
                None => {
                    let (title, base) = loose[&file_name].clone();
                    (title, base, String::new())
                }
            };
            plan.found.push(Found {
                collection: library.unwrap_or(home).to_string(),
                at_top: library.is_none(),
                series: title,
                series_rel,
                section,
                rel,
                file_name,
                size: book.size,
                mtime: book.mtime,
            });
        }
        for (name, mut child) in self.children {
            let rel = join(path, &name);
            let role = child.role.unwrap();
            plan.folders.push(Folder { path: rel.clone(), role, books: child.count, suggestion: child.suggestion.take(), pages: false });
            let title = child.name.take().unwrap_or_else(|| name.trim().to_string());
            match role {
                Role::Ignore => plan.ignored += child.count,
                Role::Library => {
                    if child.count == 0 {
                        plan.empties.push(rel.clone());
                    }
                    child.collect(&rel, home, Some(&rel), None, plan);
                }
                Role::Group => child.collect(&rel, home, library, None, plan),
                Role::Series => child.collect(&rel, home, library, Some((&title, &rel)), plan),
                Role::Section => child.collect(&rel, home, library, series, plan),
            }
        }
    }
}

pub(super) fn organize(raw: Vec<Raw>, home: &str, layout: Layout, rules: &Rules, previous: &HashSet<String>, empties: Vec<String>) -> Plan {
    let mut tree = Node::default();
    let mut plan = Plan::default();
    for name in empties {
        tree.children.entry(name).or_default();
    }
    for book in raw {
        if !crate::intake::is_comic(Path::new(book.parts.last().unwrap())) {
            let path = book.parts.join("/");
            let ignored = rules.0.get(&path) == Some(&Role::Ignore);
            if !ignored && rules.ignored(&path) {
                tree.insert(book);
                continue;
            }
            plan.folders.push(Folder {
                path,
                role: if ignored { Role::Ignore } else { Role::Section },
                books: 1,
                pages: true,
                suggestion: None,
            });
            if ignored {
                plan.ignored += 1;
                continue;
            }
        }
        tree.insert(book);
    }
    tree.classify("", false, layout, rules, previous);
    let clash = tree.children.iter().any(|(n, c)| n.eq_ignore_ascii_case(home) && c.role == Some(Role::Library));
    let main = if clash { format!("{home} (main folder)") } else { home.to_owned() };
    tree.collect("", &main, None, None, &mut plan);
    plan.folders.sort_by(|a, b| a.path.cmp(&b.path));
    plan
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    folders: Vec<Folder>,
    pub rules: Rules,
    pub token: String,
    books: usize,
    libraries: usize,
    series: usize,
    ignored: usize,
    changed: usize,
    merges: usize,
    splits: usize,
    examples: Vec<String>,
}

pub(super) fn build(conn: &Connection, root: &Path, layout: Layout, rules: Option<&Rules>, new_root: bool) -> Result<Plan> {
    anyhow::ensure!(root.is_dir(), "Your library folder ({}) isn't available. Is the drive connected?", root.display());
    let home = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Library".to_string());
    let hidden = if new_root {
        vec![]
    } else {
        conn.prepare("SELECT rel_path FROM hidden")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?
    };
    let mut raw = walk(root, rules.is_some());
    let empties = empty_libraries(root, &raw, layout, &hidden);
    raw.retain(|r| {
        let rel = r.parts.join("/");
        !hidden.iter().any(|h| rel == *h || rel.starts_with(&format!("{h}/")))
    });
    let Some(rules) = rules else {
        return Ok(Plan { found: lay_out(raw, &home, layout), empties, ..Plan::default() });
    };
    let previous = if new_root {
        HashSet::new()
    } else {
        conn.prepare("SELECT rel_path FROM series")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    Ok(organize(raw, &home, layout, rules, &previous, empties))
}

impl Plan {
    pub(super) fn suggestions(&self) -> usize {
        self.folders.iter().filter(|folder| folder.suggestion.is_some()).count()
    }

    pub(super) fn preview(&self, conn: &Connection, root: &Path, layout: Layout, rules: Rules) -> Result<Preview> {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        root.hash(&mut hash);
        rules.hash(&mut hash);
        (layout as u8).hash(&mut hash);
        self.folders.hash(&mut hash);
        // Already imported titles are advisory. A background metadata
        // refresh should never move books or invalidate a reviewed layout.
        let mut hints: HashMap<_, BTreeSet<String>> =
            self.folders.iter().filter(|f| f.suggestion.is_some()).map(|f| (f.path.as_str(), BTreeSet::new())).collect();
        let mut old = HashMap::new();
        let mut st = conn.prepare(
            "SELECT c.rel_path, s.rel_path, col.name, s.name, c.section, c.volume FROM comics c
            JOIN series s ON c.series_id=s.id JOIN collections col ON s.collection_id=col.id ORDER BY c.rel_path",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let row: (String, String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            if !hints.is_empty()
                && let Some(volume) = r.get::<_, Option<String>>(5)?.filter(|v| !v.is_empty())
            {
                for (i, _) in row.0.match_indices('/') {
                    if let Some(names) = hints.get_mut(&row.0[..i])
                        && names.len() < 3
                    {
                        names.insert(volume.clone());
                    }
                }
            }
            row.hash(&mut hash);
            old.insert(row.0, (row.1, row.2, row.3, row.4));
        }
        let mut libraries: BTreeSet<&String> = self.empties.iter().collect();
        let mut before = HashMap::<String, HashSet<&str>>::new();
        let mut after = HashMap::<&str, HashSet<String>>::new();
        let mut examples = BTreeSet::new();
        let mut changed = 0;
        for f in &self.found {
            (&f.rel, &f.series_rel, &f.collection, &f.series, &f.section).hash(&mut hash);
            libraries.insert(&f.collection);
            let sources = after.entry(&f.series_rel).or_default();
            let origin = if let Some((rel, lib, title, sec)) = old.remove(&f.rel) {
                before.entry(rel.clone()).or_default().insert(&f.series_rel);
                sources.insert(rel.clone());
                if rel == f.series_rel && lib == f.collection && title == f.series && sec == f.section {
                    continue;
                }
                format!("{lib} / {title}")
            } else {
                "New".to_string()
            };
            changed += 1;
            let section = if f.section.is_empty() { String::new() } else { format!(" / {}", f.section) };
            examples.insert(format!("{origin} → {} / {}{section}", f.collection, f.series));
        }
        for path in old.keys().filter(|path| rules.ignored(path)) {
            changed += 1;
            examples.insert(format!("{path} → Ignored"));
        }
        let mut folders = self.folders.clone();
        for folder in &mut folders {
            if let Some(names) = hints.get(folder.path.as_str()).filter(|s| !s.is_empty())
                && let Some(text) = &mut folder.suggestion
            {
                text.push_str(" Book details list ");
                text.push_str(&names.iter().cloned().collect::<Vec<_>>().join(", "));
                text.push('.');
            }
        }
        Ok(Preview {
            token: format!("{:x}", hash.finish()),
            folders,
            rules,
            books: self.found.len(),
            libraries: libraries.len(),
            series: after.len(),
            ignored: self.ignored,
            changed,
            examples: examples.into_iter().take(20).collect(),
            splits: before.values().filter(|s| s.len() > 1).count(),
            merges: after.values().filter(|s| s.len() > 1).count(),
        })
    }
}

pub fn preview(conn: &Connection, root: &Path, layout: Layout, rules: Option<Rules>) -> Result<Preview> {
    let rules = rules.or(Rules::read(conn)?).unwrap_or_default();
    build(conn, root, layout, Some(&rules), false)?.preview(conn, root, layout, rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_paths(paths: &[&str], previous: &[&str], rules: &Rules) -> Plan {
        let raw = paths.iter().map(|p| Raw { parts: p.split('/').map(String::from).collect(), size: 1, mtime: 1 }).collect();
        let previous = previous.iter().copied().map(String::from).collect();
        organize(raw, "Comics", Layout::Auto, rules, &previous, vec![])
    }

    #[test]
    fn keep_formats_and_release_bundles_with_their_series() {
        let paths = [
            "Marvel/Spider-Man Noir/Spider-Man Noir v1 (001-004)(2009)(digital)(Group)/001.cbz",
            "Marvel/Spider-Man Noir/Variant Covers/001.cbz",
            "Marvel/Ultimate Spider-Man/Omnibus/001.cbz",
            "Marvel/Ultimate Spider-Man/TPB/001.cbz",
            "Marvel/Ultimate Spider-Man/Ultimate Collection/001.cbz",
            "Marvel/Civil War/Civil War - Facsimile Edition/001.cbz",
            "Marvel/House of M/House Of M Companion/001.cbz",
            "Indie/The Deviant/The Deviant Volumes/001.cbz",
            "Manga/AKIRA/AKIRA colored/001.cbz",
            "Manga/AKIRA/35th Anniversary Edition/001.cbz",
        ];
        for previous in [&[][..], &["Marvel/Spider-Man Noir"]] {
            let plan = scan_paths(&paths, previous, &Rules::default());
            assert_eq!(plan.suggestions(), 0);
            assert_eq!(plan.found.len(), paths.len());
            for book in plan.found {
                assert_eq!(book.rel, format!("{}/{}/001.cbz", book.series_rel, book.section));
                assert_eq!(book.series_rel.split('/').count(), 2);
            }
        }
    }

    #[test]
    fn keep_ordered_arcs_and_translations_as_sections_on_first_scan() {
        let paths = [
            "Marvel/Cosmic/1 - Annihilation/001.cbz",
            "Marvel/Cosmic/2 - Conquest/001.cbz",
            "Marvel/Cosmic/3 - War of Kings/001.cbz",
            "Marvel/Cosmic/Realm of Kings/001.cbz",
            "Manga/JoJo/[Group] - JoJo - Part 01 - Phantom Blood/001.cbz",
            "Manga/JoJo/[Group] - JoJo - Part 02 - Battle Tendency/001.cbz",
            "Manga/JoJo/[Group] - JoJo - Part 03 - Stardust Crusaders/001.cbz",
            "Manga/JoJo/VIZ/Part 1/001.cbz",
        ];
        let plan = scan_paths(&paths, &[], &Rules::default());
        assert_eq!(plan.suggestions(), 0);
        assert_eq!(plan.found.len(), paths.len());
        assert!(plan.found.iter().all(|b| matches!(b.series_rel.as_str(), "Marvel/Cosmic" | "Manga/JoJo")));
        assert!(plan.found.iter().any(|b| b.section == "VIZ / Part 1"));
    }

    #[test]
    fn keep_dated_runs_and_unrelated_titles_reviewable() {
        let paths = [
            "DC/Batman/Batman (2011)/Issues/001.cbz",
            "DC/Batman/Batman (2016) (001-012)/001.cbz",
            "Manga/Favorites/20th Century Boys/001.cbz",
            "Manga/Favorites/100 Bullets/001.cbz",
            "Indie/Saga/Saga 001.cbz",
            "Indie/Saga/Behind the scenes/001.cbz",
        ];
        let plan = scan_paths(&paths, &["DC/Batman"], &Rules::default());
        let prompts: Vec<_> = plan.folders.iter().filter(|f| f.suggestion.is_some()).map(|f| f.path.as_str()).collect();
        assert_eq!(prompts, ["DC/Batman", "Manga/Favorites"]);
        assert_eq!(plan.found.iter().map(|b| &b.series_rel).collect::<HashSet<_>>().len(), 5);
    }

    #[test]
    fn incomplete_or_conflicting_sequences_need_review() {
        for last in ["3 - Another third", "5 - Missing fourth", "Unrelated"] {
            let other = format!("Indie/Reading order/{last}/001.cbz");
            let paths = [
                "Indie/Reading order/1 - Beginning/001.cbz",
                "Indie/Reading order/2 - Middle/001.cbz",
                "Indie/Reading order/3 - End/001.cbz",
                &other,
            ];
            let plan = scan_paths(&paths, &[], &Rules::default());
            assert_eq!(plan.suggestions(), 1);
            assert_eq!(plan.found.iter().map(|b| &b.series_rel).collect::<HashSet<_>>().len(), 4);
        }
    }

    #[test]
    fn numbering_does_not_override_existing_series_or_folder_choices() {
        let paths = ["DC/Reading order/01 - Batman/001.cbz", "DC/Reading order/02 - Robin/001.cbz"];
        let existing = ["DC/Reading order/01 - Batman", "DC/Reading order/02 - Robin"];
        let plan = scan_paths(&paths, &existing, &Rules::default());
        assert!(plan.found.iter().all(|b| existing.contains(&b.series_rel.as_str())));
        let mut rules = Rules::default();
        rules.0.insert(existing[0].into(), Role::Series);
        let plan = scan_paths(&paths, &[], &rules);
        assert!(plan.found.iter().all(|b| existing.contains(&b.series_rel.as_str())));
    }
}
