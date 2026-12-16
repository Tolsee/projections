//! Projects identified by their paths: several can share a restore project name
//! (the same `AssemblyName` or file name in different directories).

use anyhow::Result;
use projections_extractor_sdk::Context;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// `relative`, a path in the project examined that `..` may leave (but not the repository), however it is spelled
/// (`./src/App/App.csproj`, `src//App/App.csproj`): as one spelling, relative to the project.
pub(crate) fn normalized(cx: &Context, relative: &str) -> Result<String> {
    let repository = cx.repository_path(relative)?;
    let project: Vec<&str> = cx.project().split('/').filter(|part| !part.is_empty()).collect();
    let parts: Vec<&str> = repository.split('/').filter(|part| !part.is_empty()).collect();
    let common = project.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    let mut result = vec![".."; project.len() - common];
    result.extend(&parts[common..]);
    Ok(result.join("/"))
}

/// The longest end of the absolute `recorded` project path, from any machine and
/// either separator, that is one of `files`.
pub(crate) fn located(recorded: &str, files: &BTreeSet<&str>) -> Option<String> {
    let parts: Vec<&str> = recorded.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
    (0..parts.len())
        .map(|start| parts[start..].join("/"))
        .find(|candidate| files.contains(candidate.as_str()))
}

/// Each project's label: its name, or where several share it (NuGet names are
/// case-insensitive), its name and the fewest trailing directories of its path that
/// tell them apart, or its whole path when its directory alone can't.
pub(crate) fn labels(names: &[&str], paths: &[&str]) -> Vec<String> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        groups.entry(name.to_lowercase()).or_default().push(index);
    }
    let mut labels: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    for group in groups.values().filter(|group| group.len() > 1) {
        let directories: Vec<Vec<&str>> = group
            .iter()
            .map(|&index| {
                let mut parts: Vec<&str> = paths[index].split('/').collect();
                parts.pop();
                parts
            })
            .collect();
        let deepest = directories.iter().map(Vec::len).max().unwrap_or(0);
        let distinct = (1..=deepest).find_map(|depth| {
            let ends: Vec<String> = directories
                .iter()
                .map(|parts| parts[parts.len().saturating_sub(depth)..].join("/"))
                .collect();
            let unique: BTreeSet<&String> = ends.iter().collect();
            (unique.len() == ends.len() && ends.iter().all(|end| !end.is_empty())).then_some(ends)
        });
        for (position, &index) in group.iter().enumerate() {
            let place = distinct.as_ref().map_or(paths[index], |ends| ends[position].as_str());
            labels[index] = format!("{} ({place})", names[index]);
        }
    }
    labels
}

/// `said`, what a restore reported, with the directories of the project, the
/// repository and, when dependencies are borrowed from another checkout, that
/// checkout's, made relative to the project (`src/App/App.csproj`,
/// `../shared/Common.props`), as the extraction's paths are: MSBuild and NuGet
/// name the files of the checkout by their absolute paths, which an extraction
/// mustn't hold. Each is found in every spelling the runner refuses
/// ([`spellings`]).
pub(crate) fn unrooted(cx: &Context, said: &str) -> String {
    let Some(project) = cx.directory() else {
        return said.to_owned();
    };
    let depth = cx.project().split('/').filter(|part| !part.is_empty()).count();
    let up = "../".repeat(depth);
    let checkout = cx.checkout().ok();
    // The project's directories before the roots that hold them.
    let mut directories: Vec<(PathBuf, &str)> = vec![(project.to_owned(), "")];
    directories.extend(checkout.clone().map(|checkout| (checkout, "")));
    directories.extend(cx.repository_root().map(|repository| (repository.to_owned(), up.as_str())));
    directories.extend(
        checkout
            .and_then(|checkout| checkout.ancestors().nth(depth).map(Path::to_owned))
            .map(|root| (root, up.as_str())),
    );
    let windows = cfg!(windows);
    let mut said = said.to_owned();
    for (directory, prefix) in directories {
        for spelling in spellings(&directory.to_string_lossy(), windows) {
            said = without_root(&said, &spelling, prefix, windows);
        }
    }
    said
}

/// The spellings of the directory `root` a message may use besides its
/// percent-encoded ones ([`without_root`] matches those), longest first: on
/// Windows its verbatim form (`\\?\C:\…`, `\\?\UNC\server\…`) and its ordinary
/// one, whichever `root` is in.
pub(crate) fn spellings(root: &str, windows: bool) -> Vec<String> {
    if !windows {
        return vec![root.to_owned()];
    }
    let verbatim_share = |root: &str| {
        root.get(..8)
            .filter(|start| start.eq_ignore_ascii_case(r"\\?\UNC\"))
            .map(|_| format!(r"\\{}", &root[8..]))
    };
    let ordinary = verbatim_share(root).or_else(|| root.strip_prefix(r"\\?\").map(str::to_owned));
    match ordinary {
        Some(ordinary) => vec![root.to_owned(), ordinary],
        None => match root.strip_prefix(r"\\") {
            Some(share) => vec![format!(r"\\?\UNC\{share}"), root.to_owned()],
            None => vec![format!(r"\\?\{root}"), root.to_owned()],
        },
    }
}

/// `text` with each occurrence of the directory `root` replaced by `prefix`, a
/// relative directory ending in `/` or empty for `.`: `root/src/App.cs` becomes
/// `{prefix}src/App.cs`, and `root` alone `.` or `prefix` without its `/`. Each
/// byte of `root` may be written as it is or as a `%XX` escape, in either case,
/// as a `file:` URL may write it. On Windows a path may be spelt with either
/// separator and in any ASCII case. A sibling whose name only begins with the
/// root's last name (`/w/repo2` beside `/w/repo`) isn't the root.
pub(crate) fn without_root(text: &str, root: &str, prefix: &str, windows: bool) -> String {
    let separator = |byte: u8| byte == b'/' || (windows && byte == b'\\');
    let same = |a: u8, b: u8| {
        if windows {
            (separator(a) && separator(b)) || a.eq_ignore_ascii_case(&b)
        } else {
            a == b
        }
    };
    let root = root
        .trim_end_matches(|character: char| character.is_ascii() && separator(character as u8))
        .as_bytes();
    if root.is_empty() {
        return text.to_owned();
    }
    let text = text.as_bytes();
    // The byte a `%XX` escape at `at` writes, and where the next one starts.
    let escaped = |at: usize| -> Option<(u8, usize)> {
        let hex = text.get(at + 1..at + 3).filter(|_| text[at] == b'%')?;
        let byte = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
        Some((byte, at + 3))
    };
    // The ways the text at `at` may continue: its byte as written, and the byte an escape there writes.
    let readings = |at: usize| text.get(at).map(|byte| (*byte, at + 1)).into_iter().chain(escaped(at));
    // Where `root` ends when it is written at `at`, each byte as it is or escaped, where what follows ends its last
    // name (`ends`), trying both readings where a `%` could be either (a directory named `my%20repo`).
    fn ends_at(
        root: &[u8],
        at: usize,
        readings: &dyn Fn(usize) -> Vec<(u8, usize)>,
        same: &dyn Fn(u8, u8) -> bool,
        ends: &dyn Fn(usize) -> bool,
    ) -> Option<usize> {
        let Some((expected, rest)) = root.split_first() else {
            return ends(at).then_some(at);
        };
        readings(at)
            .into_iter()
            .filter(|(byte, _)| same(*byte, *expected))
            .find_map(|(_, next)| ends_at(rest, next, readings, same, ends))
    }
    let read = |at: usize| readings(at).collect::<Vec<_>>();
    let continues_name = |byte: u8| byte.is_ascii_alphanumeric() || byte >= 0x80 || matches!(byte, b'-' | b'_' | b'~');
    // Whether what follows a match at `at` ends the root's last name, as written or as an escape writes it: the
    // runner refuses the root if either does.
    let ends = |at: usize| match read(at).as_slice() {
        [] => true,
        readings => readings.iter().any(|(byte, next)| match byte {
            b'.' => !read(*next).iter().any(|(byte, _)| continues_name(*byte)),
            byte => !continues_name(*byte),
        }),
    };
    let mut result = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let Some(at) = ends_at(root, index, &read, &same, &ends) else {
            result.push(text[index]);
            index += 1;
            continue;
        };
        match read(at).into_iter().find(|(byte, _)| separator(*byte)) {
            Some((_, next)) => {
                result.extend_from_slice(prefix.as_bytes());
                index = next;
            }
            None => {
                result.extend_from_slice(prefix.strip_suffix('/').unwrap_or(".").as_bytes());
                index = at;
            }
        }
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// The project file `relative` (`../Lib/Lib.csproj`, either separator) names from
/// the directory of the project at `path`, or `None` outside the project examined.
pub(crate) fn joined(path: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::{spellings, without_root};

    /// `said` with every spelling of `root` made `prefix`, as [`super::unrooted`] does.
    fn unrooted(said: &str, root: &str, prefix: &str, windows: bool) -> String {
        spellings(root, windows)
            .iter()
            .fold(said.to_owned(), |said, spelling| without_root(&said, spelling, prefix, windows))
    }

    #[test]
    fn a_root_is_found_percent_encoded_and_in_its_verbatim_forms() {
        let drive = r"C:\src\my repo";
        for (said, expected) in [
            ("feed file:///C:/src/my%20repo/feed failed", "feed file:///feed failed"),
            (r"at \\?\C:\src\my repo\src\App.csproj", r"at src\App.csproj"),
            (r"at \\?\c:\SRC\my repo", "at ."),
        ] {
            assert_eq!(unrooted(said, drive, "", true), expected, "{said}");
        }
        let share = r"\\server\share\repo";
        for (said, expected) in [
            (r"at \\?\UNC\server\share\repo\App.csproj", "at App.csproj"),
            (r"at \\server\share\repo\App.csproj", "at App.csproj"),
            ("at file://server/share/repo/App.csproj", "at file:App.csproj"),
        ] {
            assert_eq!(unrooted(said, share, "", true), expected, "{said}");
        }
        assert_eq!(
            unrooted(
                "file:///tmp/my%20repo/feed and /tmp/my repo/App.csproj",
                "/tmp/my repo",
                "../",
                false
            ),
            "file://../feed and ../App.csproj"
        );
        // Escaped as any encoder chooses, in either hex case; on Unix the path's own case still counts.
        for said in [
            "file:///tmp/my%20repo(1)/feed",
            "file:///tmp/my%20repo%281%29/feed",
            "file:///tmp/my%20repo%281%29%2ffeed",
        ] {
            assert_eq!(unrooted(said, "/tmp/my repo(1)", "", false), "file://feed", "{said}");
        }
        assert_eq!(
            unrooted("file:///TMP/my%20repo/feed", "/tmp/my repo", "", false),
            "file:///TMP/my%20repo/feed"
        );
        assert_eq!(
            unrooted("file:///C:/src/my%20repo(1)/feed", r"C:\src\my repo(1)", "", true),
            "file:///feed"
        );
        // A `%` the directory's own name holds matches as written, and escaped.
        for (said, expected) in [
            ("at /tmp/my%20repo/shared/Common.csproj", "at shared/Common.csproj"),
            ("at file:///tmp/my%2520repo/shared/Common.csproj", "at file://shared/Common.csproj"),
        ] {
            assert_eq!(unrooted(said, "/tmp/my%20repo", "", false), expected, "{said}");
        }
        // Whichever reading of a `%` lets the whole root end where its name does.
        assert_eq!(
            unrooted("file:///tmp/repo%2525/shared/Common.csproj", "/tmp/repo%25", "", false),
            "file://shared/Common.csproj"
        );
        // What follows the root ends its name if it does as written or as an escape writes it.
        assert_eq!(unrooted("at /tmp/repo%41", "/tmp/repo", "", false), "at .%41");
    }

    #[test]
    fn a_verbatim_root_is_found_in_its_ordinary_spellings_too() {
        for (root, said, expected) in [
            (r"\\?\C:\src\repo", r"at C:\src\repo\App.csproj", "at App.csproj"),
            (r"\\?\C:\src\repo", "at file:///C:/src/repo/App.csproj", "at file:///App.csproj"),
            (r"\\?\C:\src\repo", r"at \\?\C:\src\repo\App.csproj", "at App.csproj"),
            (r"\\?\UNC\server\share\repo", r"at \\server\share\repo\App.csproj", "at App.csproj"),
            (
                r"\\?\UNC\server\share\repo",
                "at file://server/share/repo/App.csproj",
                "at file:App.csproj",
            ),
        ] {
            assert_eq!(unrooted(said, root, "", true), expected, "{root}: {said}");
        }
    }

    #[test]
    fn a_root_is_made_relative_however_windows_spells_it() {
        let root = r"C:\src\My Repo";
        for (said, expected) in [
            (
                r"error at C:\src\My Repo\src\App\App.csproj: no",
                r"error at src\App\App.csproj: no",
            ),
            (r"error at c:/SRC/my repo/src/App.csproj: no", "error at src/App.csproj: no"),
            (r"restoring C:\src\My Repo: failed", "restoring .: failed"),
            (r"beside C:\src\My Repo2\App.csproj", r"beside C:\src\My Repo2\App.csproj"),
        ] {
            assert_eq!(without_root(said, root, "", true), expected, "{said}");
        }
        assert_eq!(
            without_root(r"'C:\src\My Repo\shared\Common.props'", r"C:\src\My Repo\", "../../", true),
            r"'../../shared\Common.props'"
        );
    }

    #[test]
    fn elsewhere_a_root_is_compared_as_written() {
        assert_eq!(without_root("in /w/repo/src/App.csproj", "/w/repo", "", false), "in src/App.csproj");
        assert_eq!(without_root("cd /w/repo: exit 1", "/w/repo", "../", false), "cd ..: exit 1");
        for unchanged in ["/W/REPO/src/App.csproj", "/w/repo-old/App.csproj", "/w/repo.git/HEAD"] {
            assert_eq!(without_root(unchanged, "/w/repo", "", false), unchanged);
        }
    }
}
