use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_RECENT_IMAGES: usize = 12;

pub fn recent_screenshots() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let screenshots = env::var_os("XDG_SCREENSHOTS_DIR")
        .map(|path| expand_home(PathBuf::from(path), home.as_deref()));
    let pictures = pictures_directory(home.as_deref());
    discover_recent_images(home.as_deref(), screenshots.as_deref(), pictures.as_deref())
}

fn pictures_directory(home: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = env::var_os("XDG_PICTURES_DIR") {
        return Some(expand_home(PathBuf::from(path), home));
    }

    let home = home?;
    let config_dir = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let user_dirs_file = config_dir.join("user-dirs.dirs");
    let configured = fs::read_to_string(user_dirs_file)
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                let value = line.strip_prefix("XDG_PICTURES_DIR=")?;
                let value = value.trim().trim_matches('"');
                Some(expand_home(PathBuf::from(value), Some(home)))
            })
        });
    configured.or_else(|| Some(home.join("Pictures")))
}

fn expand_home(path: PathBuf, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return path;
    };
    let Some(value) = path.to_str() else {
        return path;
    };
    if let Some(remainder) = value.strip_prefix("$HOME/") {
        home.join(remainder)
    } else if value == "$HOME" || value == "~" {
        home.to_path_buf()
    } else if let Some(remainder) = value.strip_prefix("~/") {
        home.join(remainder)
    } else {
        path
    }
}

pub fn discover_recent_images(
    home: Option<&Path>,
    screenshots_dir: Option<&Path>,
    pictures_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut screenshot_dirs = Vec::new();
    if let Some(directory) = screenshots_dir {
        push_unique(&mut screenshot_dirs, directory.to_path_buf());
    }
    if let Some(directory) = pictures_dir {
        push_unique(&mut screenshot_dirs, directory.join("Screenshots"));
    }
    if let Some(directory) = home {
        push_unique(&mut screenshot_dirs, directory.join("Pictures/Screenshots"));
    }

    let mut found = HashSet::new();
    let mut images = Vec::new();
    for directory in screenshot_dirs {
        collect_images(&directory, &mut found, &mut images);
    }

    if images.is_empty() {
        if let Some(directory) = pictures_dir
            .map(Path::to_path_buf)
            .or_else(|| home.map(|directory| directory.join("Pictures")))
        {
            collect_images(&directory, &mut found, &mut images);
        }
    }

    images.sort_by(|(left_path, left_time), (right_path, right_time)| {
        right_time
            .cmp(left_time)
            .then_with(|| left_path.cmp(right_path))
    });
    images
        .into_iter()
        .take(MAX_RECENT_IMAGES)
        .map(|(path, _)| path)
        .collect()
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}

fn collect_images(
    directory: &Path,
    seen: &mut HashSet<PathBuf>,
    images: &mut Vec<(PathBuf, std::time::SystemTime)>,
) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_supported_image(&path) || !seen.insert(path.clone()) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
        images.push((path, modified));
    }
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    fn test_directory(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!("webclip-{name}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn create_image(path: &Path, modified_seconds: u64) {
        fs::write(path, b"test image data").unwrap();
        let file = File::options().write(true).open(path).unwrap();
        file.set_times(
            fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(modified_seconds)),
        )
        .unwrap();
    }

    #[test]
    fn screenshots_are_filtered_and_sorted_newest_first() {
        let home = test_directory("recent-sort");
        let pictures = home.join("Pictures");
        let screenshots = pictures.join("Screenshots");
        fs::create_dir_all(&screenshots).unwrap();
        create_image(&screenshots.join("older.png"), 100);
        create_image(&screenshots.join("newest.WEBP"), 200);
        fs::write(screenshots.join("notes.txt"), b"not an image").unwrap();
        create_image(&pictures.join("fallback.png"), 300);

        let images = discover_recent_images(Some(&home), None, Some(&pictures));

        assert_eq!(
            images,
            vec![
                screenshots.join("newest.WEBP"),
                screenshots.join("older.png")
            ]
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn discovery_reflects_new_and_removed_images() {
        let home = test_directory("recent-refresh");
        let screenshots = home.join("Pictures/Screenshots");
        fs::create_dir_all(&screenshots).unwrap();
        let old = screenshots.join("old.png");
        let new = screenshots.join("new.png");
        create_image(&old, 100);
        assert_eq!(
            discover_recent_images(Some(&home), None, None),
            vec![old.clone()]
        );

        fs::remove_file(old).unwrap();
        create_image(&new, 200);
        assert_eq!(discover_recent_images(Some(&home), None, None), vec![new]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn pictures_fallback_is_non_recursive() {
        let home = test_directory("recent-fallback");
        let pictures = home.join("Pictures");
        fs::create_dir_all(pictures.join("Nested")).unwrap();
        create_image(&pictures.join("photo.jpeg"), 100);
        create_image(&pictures.join("Nested/hidden.png"), 200);

        let images = discover_recent_images(Some(&home), None, Some(&pictures));

        assert_eq!(images, vec![pictures.join("photo.jpeg")]);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn extension_matching_is_case_insensitive() {
        assert!(is_supported_image(Path::new("capture.JpEg")));
        assert!(is_supported_image(Path::new("capture.GIF")));
        assert!(!is_supported_image(Path::new("capture.bmp")));
    }
}
