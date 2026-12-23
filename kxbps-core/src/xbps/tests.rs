use super::*;

const INSTALLED: &str = include_str!("../../tests/fixtures/xbps/installed.txt");
const UPDATES: &str = include_str!("../../tests/fixtures/xbps/updates.txt");
const SEARCH: &str = include_str!("../../tests/fixtures/xbps/search.txt");
const REPOS: &str = include_str!("../../tests/fixtures/xbps/repos.txt");
const REPOS_0607: &str = include_str!("../../tests/fixtures/xbps/repos-0.60.7.txt");
const PROPERTY: &str = include_str!("../../tests/fixtures/xbps/property.txt");
const MANUAL: &str = include_str!("../../tests/fixtures/xbps/manual.txt");

fn line_error(result: Result<impl std::fmt::Debug, XbpsError>) -> (usize, String) {
    match result {
        Err(XbpsError::MalformedLine { line, text, .. }) => (line, text),
        other => panic!("expected a malformed line, got {other:?}"),
    }
}

#[test]
fn installed_happy_path() {
    let packages = parse_installed(INSTALLED).expect("fixture parses");
    assert_eq!(packages.len(), 6);
    let first = &packages[0];
    assert_eq!(first.name, "AppStream");
    assert_eq!(first.version, "1.1.2_1");
    assert_eq!(first.pkgver, "AppStream-1.1.2_1");
    assert_eq!(first.state, InstallState::Installed);
    assert_eq!(
        first.description,
        "Tools and libraries to work with AppStream metadata"
    );
}

#[test]
fn installed_splits_tricky_package_names() {
    let packages = parse_installed(
        "ii lib32-glibc-2.41_1 32-bit glibc\n\
         ii python3-3.13.1_1 Python 3\n\
         ii linux6.18-headers-6.18.63_1 Headers\n\
         ii UEFITool-A76_1 UEFI firmware tool\n",
    )
    .expect("names with digits, hyphens and letter versions parse");
    let names: Vec<(&str, &str)> = packages
        .iter()
        .map(|p| (p.name.as_str(), p.version.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("lib32-glibc", "2.41_1"),
            ("python3", "3.13.1_1"),
            ("linux6.18-headers", "6.18.63_1"),
            ("UEFITool", "A76_1"),
        ]
    );
}

#[test]
fn installed_accepts_unpacked_state_and_empty_description() {
    let packages = parse_installed("uu foo-1.0_1\n").expect("uu parses");
    assert_eq!(packages[0].state, InstallState::Unpacked);
    assert_eq!(packages[0].description, "");
}

#[test]
fn installed_keeps_a_half_removed_package_among_installed_ones() {
    let packages = parse_installed(
        "ii good-1.0_1 Fine\n\
         hr half-2.0_1 Half removed\n\
         ?? odd-3.0_1 Unknown\n",
    )
    .expect("a half-removed or unknown row does not fail the list");
    let names: Vec<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["good", "half", "odd"]);
}

#[test]
fn installed_reports_each_documented_state() {
    let packages = parse_installed(
        "ii good-1.0_1 Fine\n\
         uu unpacked-1.0_1 Needs configure\n\
         hr half-2.0_1 Half removed\n\
         ?? odd-3.0_1 Unknown\n",
    )
    .expect("the documented states parse");
    let states: Vec<InstallState> = packages.iter().map(|p| p.state).collect();
    assert_eq!(
        states,
        [
            InstallState::Installed,
            InstallState::Unpacked,
            InstallState::HalfRemoved,
            InstallState::Unknown,
        ]
    );
    let printed: Vec<&str> = states.iter().map(|state| state.as_str()).collect();
    assert_eq!(printed, ["ii", "uu", "hr", "??"]);
}

#[test]
fn only_ii_and_uu_count_as_installed() {
    assert!(InstallState::Installed.is_installed());
    assert!(InstallState::Unpacked.is_installed());
    assert!(!InstallState::HalfRemoved.is_installed());
    assert!(!InstallState::Unknown.is_installed());
}

#[test]
fn a_documented_state_survives_a_json_round_trip() {
    let packages = parse_installed("hr half-2.0_1 Half removed\n").expect("hr parses");
    let json = serde_json::to_string(&packages).expect("serialises");
    assert!(json.contains(r#""state":"hr""#), "{json}");
    let back: Vec<InstalledPackage> = serde_json::from_str(&json).expect("deserialises");
    assert_eq!(back, packages);
}

#[test]
fn installed_rejects_a_malformed_line() {
    let (line, text) = line_error(parse_installed(
        "ii good-1.0_1 Fine\n\
         ii broken-without-revision Description\n",
    ));
    assert_eq!(line, 2);
    assert_eq!(text, "ii broken-without-revision Description");
}

#[test]
fn installed_rejects_an_unknown_state() {
    let (line, _) = line_error(parse_installed("ii good-1.0_1 Fine\nxx bad-1.0_1 Odd\n"));
    assert_eq!(line, 2);
    let (line, _) = line_error(parse_installed("ii good-1.0_1 Fine\n??? bad-1.0_1 Odd\n"));
    assert_eq!(line, 2, "a token longer than two characters is not a state");
}

#[test]
fn installed_rejects_an_interior_blank_line() {
    let (line, _) = line_error(parse_installed("ii good-1.0_1 Fine\n\nii two-1.0_1 Fine\n"));
    assert_eq!(line, 2);
}

#[test]
fn installed_allows_trailing_blank_lines() {
    let packages = parse_installed("ii good-1.0_1 Fine\n\n\n").expect("trailing blanks parse");
    assert_eq!(packages.len(), 1);
}

#[test]
fn installed_rejects_empty_output() {
    assert_eq!(parse_installed(""), Err(XbpsError::Empty));
    assert_eq!(parse_installed("\n \n"), Err(XbpsError::Empty));
}

#[test]
fn updates_happy_path() {
    let entries = parse_updates(UPDATES).expect("fixture parses");
    assert_eq!(entries.len(), 7);
    let chromium = &entries[0];
    assert_eq!(chromium.name, "chromium");
    assert_eq!(chromium.version, "157.0.8103.50_1");
    assert_eq!(chromium.action, XbpsAction::Update);
    assert_eq!(chromium.arch, "x86_64");
    assert_eq!(chromium.repository, "https://repo-de.voidlinux.org/current");
    assert_eq!(chromium.installed_size, 426_243_959);
    assert_eq!(chromium.download_size, 153_176_879);
}

#[test]
fn updates_reads_every_documented_action() {
    let input = "a-1.0_1 install x86_64 https://r/current 1 2\n\
                 b-1.0_1 update x86_64 https://r/current 3 4\n\
                 c-1.0_1 remove x86_64 https://r/current 5 6\n\
                 d-1.0_1 configure x86_64 https://r/current 7 8\n\
                 e-1.0_1 reinstall x86_64 https://r/current 9 10\n";
    let actions: Vec<XbpsAction> = parse_updates(input)
        .expect("all actions parse")
        .iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(
        actions,
        [
            XbpsAction::Install,
            XbpsAction::Update,
            XbpsAction::Remove,
            XbpsAction::Configure,
            XbpsAction::Reinstall,
        ]
    );
}

#[test]
fn updates_rejects_a_short_line() {
    let (line, text) = line_error(parse_updates(
        "a-1.0_1 update x86_64 https://r/current 1 2\n\
         b-1.0_1 update x86_64 https://r/current\n",
    ));
    assert_eq!(line, 2);
    assert_eq!(text, "b-1.0_1 update x86_64 https://r/current");
}

#[test]
fn updates_rejects_an_unknown_action_and_a_bad_size() {
    assert!(parse_updates("a-1.0_1 upgrade x86_64 https://r 1 2\n").is_err());
    assert!(parse_updates("a-1.0_1 install x86_64 https://r 1 2x\n").is_err());
}

#[test]
fn updates_accept_empty_output() {
    assert_eq!(parse_updates(""), Ok(Vec::new()));
}

#[test]
fn updates_skip_a_removal_notice() {
    let entries = parse_updates(
        "Package `zramen' is not currently installed.\n\
         htop-3.5.3_1 remove x86_64 https://r/current 1 2\n",
    )
    .expect("the notice is not a table line");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "htop");
}

#[test]
fn search_happy_path() {
    let hits = parse_search(SEARCH).expect("fixture parses");
    assert_eq!(hits.len(), 9);
    let first = &hits[0];
    assert_eq!(first.name, "apvlv");
    assert_eq!(first.version, "0.5.0_1");
    assert!(!first.installed);
    assert_eq!(first.description, "Vim-like PDF/DJVU/TXT viewer");
    let installed = hits.last().expect("fixture has an installed hit");
    assert_eq!(installed.name, "AppStream");
    assert!(installed.installed);
}

#[test]
fn search_marks_installed_hits() {
    let hits = parse_search("[-] apvlv-0.5.0_1 Viewer\n[*] vim-9.2.1031_1 Editor\n")
        .expect("both tags parse");
    assert!(!hits[0].installed);
    assert!(hits[1].installed);
    assert_eq!(hits[1].name, "vim");
}

#[test]
fn search_rejects_a_malformed_tag() {
    let (line, text) = line_error(parse_search("[-] good-1.0_1 Fine\n[iu] bad-1.0_1 Odd\n"));
    assert_eq!(line, 2);
    assert_eq!(text, "[iu] bad-1.0_1 Odd");
    // `ii` belongs to `-l`, not search.
    assert!(parse_search("[ii] vim-9.2.1031_1 Editor\n").is_err());
}

#[test]
fn search_rejects_a_pkgver_without_a_revision() {
    let (line, text) = line_error(parse_search("[-] good-1.0_1 Fine\n[-] bad-1.0 Odd\n"));
    assert_eq!(line, 2);
    assert_eq!(text, "[-] bad-1.0 Odd");
}

#[test]
fn search_accepts_empty_output() {
    assert_eq!(parse_search(""), Ok(Vec::new()));
}

#[test]
fn repos_happy_path() {
    let repos = parse_repos(REPOS).expect("fixture parses");
    assert_eq!(repos.len(), 5);
    assert_eq!(repos[0].count, 14_835);
    assert_eq!(repos[0].url, "https://repo-de.voidlinux.org/current");
    assert!(repos[0].signed);
    assert!(repos[0].available());
}

#[test]
fn repos_reads_an_unavailable_repository_without_note() {
    let repos = parse_repos("-1 https://repo.example.invalid/current\n")
        .expect("an unavailable repository parses");
    assert_eq!(repos[0].count, -1);
    assert!(!repos[0].signed);
    assert!(!repos[0].available());
}

#[test]
fn repos_accepts_the_notes_xbps_0607_prints() {
    let repos = parse_repos(REPOS_0607).expect("the 0.60.7 output parses");
    assert_eq!(repos.len(), 5);
    assert_eq!(repos[0].url, "https://repo-fi.voidlinux.org/current");
    assert_eq!(repos[4].url, "https://repo-de.voidlinux.org/current");
    assert_eq!(repos[4].count, 14_836);
    assert!(repos[4].signed);
}

#[test]
fn maybe_signed_repository_parses_without_a_local_key() {
    let repos = parse_repos("   -1 https://repo-fi.voidlinux.org/current (RSA maybe-signed)\n")
        .expect("a maybe-signed repository parses");
    assert_eq!(repos[0].count, -1);
    assert_eq!(repos[0].url, "https://repo-fi.voidlinux.org/current");
    assert!(
        !repos[0].signed,
        "maybe-signed is not verified locally, so it is not signed"
    );
}

#[test]
fn a_minus_one_count_is_not_an_available_repository() {
    let repos = parse_repos(REPOS_0607).expect("the 0.60.7 output parses");
    assert_eq!(repos[0].count, -1);
    assert!(!repos[0].available(), "-1 means no index");
    assert!(repos[1].available());
}

#[test]
fn an_unsigned_repository_without_a_note_parses() {
    let repos = parse_repos("10 https://repo.example.invalid/current\n")
        .expect("an unsigned repository without a note parses");
    assert_eq!(repos[0].count, 10);
    assert_eq!(repos[0].url, "https://repo.example.invalid/current");
    assert!(!repos[0].signed);
    assert!(repos[0].available());
}

#[test]
fn an_unsigned_local_repository_parses() {
    let repos = parse_repos(
        "14440 https://repo-default.voidlinux.org/current (RSA signed)\n\
         \x20   1 /home/kx/void-packages/hostdir/binpkgs (RSA unsigned)\n",
    )
    .expect("an unsigned local repository parses");
    assert_eq!(repos.len(), 2);
    assert!(repos[0].signed);
    assert_eq!(repos[1].count, 1);
    assert_eq!(repos[1].url, "/home/kx/void-packages/hostdir/binpkgs");
    assert!(
        !repos[1].signed,
        "an unsigned index is not signed, and that is a legal repository"
    );
    assert!(repos[1].available());
}

#[test]
fn repos_rejects_a_bad_count_or_note() {
    let (line, text) = line_error(parse_repos(
        "10 https://r/current (RSA signed)\n\
         many https://r/current (RSA signed)\n",
    ));
    assert_eq!(line, 2);
    assert_eq!(text, "many https://r/current (RSA signed)");
    assert!(parse_repos("10 https://r/current (unsigned)\n").is_err());
    assert!(parse_repos("10 https://r/current (Staged) (unsigned)\n").is_err());
    assert!(
        parse_repos("10 https://r/current (RSA signed) (Staged)\n").is_err(),
        "the staged marker comes before the signature note, not after it"
    );
}

#[test]
fn repos_rejects_empty_output() {
    assert_eq!(parse_repos(""), Err(XbpsError::Empty));
}

#[test]
fn repos_accepts_the_staged_marker_xbps_prints() {
    let repos = parse_repos("14837 https://repo-fi.voidlinux.org/current (Staged) (RSA signed)\n")
        .expect("a staged repository parses");
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].count, 14837);
    assert_eq!(repos[0].url, "https://repo-fi.voidlinux.org/current");
    assert!(
        repos[0].signed,
        "the signature note behind the staged marker is still read"
    );
}

#[test]
fn a_staged_maybe_signed_repository_is_not_signed() {
    let repos =
        parse_repos("   -1 https://repo-fi.voidlinux.org/current (Staged) (RSA maybe-signed)\n")
            .expect("a staged maybe-signed repository parses");
    assert_eq!(repos[0].count, -1);
    assert_eq!(repos[0].url, "https://repo-fi.voidlinux.org/current");
    assert!(
        !repos[0].signed,
        "maybe-signed is not verified locally, so it is not signed"
    );
}

#[test]
fn a_staged_repository_without_a_signature_note_parses() {
    let repos = parse_repos("10 https://repo.example.invalid/current (Staged)\n")
        .expect("a staged repository without a signature note parses");
    assert_eq!(repos[0].count, 10);
    assert_eq!(repos[0].url, "https://repo.example.invalid/current");
    assert!(!repos[0].signed);
}

#[test]
fn a_mixed_listing_with_a_staged_repository_parses_every_entry() {
    let repos = parse_repos(
        "14837 https://repo-fi.voidlinux.org/current (Staged) (RSA signed)\n\
         5 https://khame.github.io/void-packages/ (RSA signed)\n\
         67 https://repo-de.voidlinux.org/current/nonfree (RSA signed)\n",
    )
    .expect("a mixed listing parses");
    assert_eq!(repos.len(), 3);
    assert_eq!(repos[0].url, "https://repo-fi.voidlinux.org/current");
    assert_eq!(repos[0].count, 14837);
    assert!(repos[0].signed);
    assert_eq!(repos[1].url, "https://khame.github.io/void-packages/");
    assert_eq!(
        repos[2].url,
        "https://repo-de.voidlinux.org/current/nonfree"
    );
    assert!(repos[2].signed);
}

#[test]
fn property_returns_the_trimmed_value() {
    assert_eq!(parse_property(PROPERTY), Ok("AppStream-1.1.2_1".to_owned()));
    assert_eq!(parse_property("  1.2.3_1 \n"), Ok("1.2.3_1".to_owned()));
}

#[test]
fn property_rejects_empty_output() {
    assert_eq!(parse_property(""), Err(XbpsError::Empty));
    assert_eq!(parse_property(" \n\t\n"), Err(XbpsError::Empty));
}

#[test]
fn properties_map_one_value_per_requested_property_in_order() {
    let properties = [
        "pkgver",
        "short_desc",
        "homepage",
        "license",
        "installed_size",
        "repository",
        "state",
    ];
    let input = "bash-5.3_2\nGNU Bourne Again Shell\nhttps://www.gnu.org\nGPL-2.0-or-later\n7809KB\nhttps://r/current\ninstalled\n";
    let map = parse_properties(input, &properties).expect("the answer maps");
    assert_eq!(map["pkgver"], "bash-5.3_2");
    assert_eq!(map["short_desc"], "GNU Bourne Again Shell");
    assert_eq!(map["homepage"], "https://www.gnu.org");
    assert_eq!(map["license"], "GPL-2.0-or-later");
    assert_eq!(map["installed_size"], "7809KB");
    assert_eq!(map["repository"], "https://r/current");
    assert_eq!(map["state"], "installed");
}

#[test]
fn properties_trim_each_value() {
    let properties = ["pkgver", "short_desc"];
    let map = parse_properties(" vim-9.2.1031_1 \n Vim editor \n", &properties).expect("trims");
    assert_eq!(map["pkgver"], "vim-9.2.1031_1");
    assert_eq!(map["short_desc"], "Vim editor");
}

#[test]
fn properties_reject_empty_output() {
    let properties = ["pkgver", "short_desc"];
    assert_eq!(parse_properties("", &properties), Err(XbpsError::Empty));
}

#[test]
fn properties_reject_a_wrong_value_count() {
    let properties = ["pkgver", "short_desc", "homepage"];
    let error = parse_properties("bash-5.3_2\nGNU Bourne Again Shell\n", &properties)
        .expect_err("three properties need three values");
    assert!(matches!(error, XbpsError::MalformedLine { .. }), "{error}");
}

#[test]
fn properties_reject_an_interior_blank_line() {
    let properties = ["pkgver", "short_desc"];
    assert!(parse_properties("bash-5.3_2\n\nGNU Bourne Again Shell\n", &properties).is_err());
}

#[test]
fn split_pkgver_rejects_a_missing_revision() {
    assert_eq!(split_pkgver("foo-1.0"), None);
    assert_eq!(split_pkgver("1.0_1"), None);
    assert_eq!(split_pkgver(""), None);
}

#[test]
fn split_pkgver_handles_a_hyphenated_name() {
    // Split at the last hyphen: `foo-1.0`.
    assert_eq!(split_pkgver("foo-1.0-rc1_1"), Some(("foo-1.0", "rc1_1")));
}

#[test]
fn split_pkgver_handles_letter_versions() {
    assert_eq!(split_pkgver("UEFITool-A76_1"), Some(("UEFITool", "A76_1")));
    assert_eq!(split_pkgver("mksh-R59c_2"), Some(("mksh", "R59c_2")));
    assert_eq!(
        split_pkgver("libui-32bit-alpha4.1_2"),
        Some(("libui-32bit", "alpha4.1_2"))
    );
    assert_eq!(
        split_pkgver("vapoursynth-devel-32bit-R66_4"),
        Some(("vapoursynth-devel-32bit", "R66_4"))
    );
}

#[test]
fn pkgver_list_reads_the_manual_fixture() {
    let names = parse_pkgver_list(MANUAL).expect("fixture parses");
    assert_eq!(
        names,
        [
            "NetworkManager".to_owned(),
            "Signal-Desktop".to_owned(),
            "alsa-plugins-pulseaudio".to_owned(),
        ]
    );
}

#[test]
fn pkgver_list_accepts_empty_output() {
    // Empty answers are real: held, orphaned, manual.
    // Those commands exit 0 with no output.
    assert_eq!(parse_pkgver_list(""), Ok(Vec::new()));
    assert_eq!(parse_pkgver_list("\n \n"), Ok(Vec::new()));
}

#[test]
fn pkgver_list_rejects_a_pkgver_without_a_revision() {
    let (line, text) = line_error(parse_pkgver_list(
        "good-1.0_1\n\
         broken-no-revision\n",
    ));
    assert_eq!(line, 2);
    assert_eq!(text, "broken-no-revision");
}

#[test]
fn pkgver_list_rejects_extra_fields_on_a_line() {
    let (line, _) = line_error(parse_pkgver_list("good-1.0_1\nbad-1.0_1 unexpected\n"));
    assert_eq!(line, 2);
    assert!(
        parse_pkgver_list("bad 1.0_1\n").is_err(),
        "spaces are not part of a pkgver"
    );
}

#[test]
fn pkgver_list_allows_trailing_blank_lines_only() {
    let names = parse_pkgver_list("good-1.0_1\n\n\n").expect("trailing blanks parse");
    assert_eq!(names, vec!["good".to_owned()]);
    let (line, _) = line_error(parse_pkgver_list("good-1.0_1\n\nother-1.0_1\n"));
    assert_eq!(line, 2, "an interior blank line is a format change");
}

#[test]
fn depends_reads_one_line_per_dependency() {
    let depends = parse_depends("glibc>=2.41_1\nbash>=5.0\n").expect("dependencies parse");
    assert_eq!(depends, vec!["glibc>=2.41_1", "bash>=5.0"]);
}

#[test]
fn depends_accepts_empty_output() {
    assert_eq!(parse_depends(""), Ok(Vec::new()));
}

#[test]
fn depends_rejects_an_interior_blank_line() {
    let (line, text) = line_error(parse_depends("glibc>=2.41_1\n\nbash>=5.0\n"));
    assert_eq!(line, 2);
    assert_eq!(text, "");
}

#[test]
fn human_sizes_use_base_1024_and_keep_the_printed_precision() {
    assert_eq!(parse_human_size("215KB"), Some(220_160));
    assert_eq!(parse_human_size("9.8MB"), Some(10_276_044));
    assert_eq!(parse_human_size("762B"), Some(762));
    assert_eq!(parse_human_size("2MB"), Some(2_097_152));
    assert_eq!(parse_human_size("nonsense"), None);
    assert_eq!(parse_human_size(""), None);
}

#[test]
fn a_size_beyond_u64_is_refused() {
    let absurd = format!("{}GB", "9".repeat(60));
    assert_eq!(parse_human_size(&absurd), None);
    assert_eq!(parse_human_size("1GB"), Some(1_073_741_824));
}

#[test]
fn size_list_reads_installed_and_repository_takes() {
    let installed = parse_size_list("hello-2.12.3_1: 215KB\nzramen-0.2.4_1: 9.8MB\n")
        .expect("installed sizes parse");
    assert_eq!(installed.len(), 2);
    assert_eq!(installed[0].name, "hello");
    assert_eq!(installed[0].version, "2.12.3_1");
    assert_eq!(installed[0].bytes, 220_160);
    assert_eq!(installed[0].repository, None);

    let repository =
        parse_size_list("0ad-0.28.0_1: 4381KB (https://repo-de.voidlinux.org/current)\n")
            .expect("repository sizes parse");
    assert_eq!(repository[0].name, "0ad");
    assert_eq!(repository[0].bytes, 4_486_144);
    assert_eq!(
        repository[0].repository.as_deref(),
        Some("https://repo-de.voidlinux.org/current")
    );
}

#[test]
fn size_list_parses_the_four_digit_megabytes_the_repository_printer_emits() {
    // `-R` prints 1633MB, no unit switch.
    // A GB-only parser would reject it.
    let entries =
        parse_size_list("0ad-data-0.28.0_1: 1633MB (https://repo-de.voidlinux.org/current)\n")
            .expect("a four-digit megabyte value parses");
    assert_eq!(entries[0].bytes, 1_712_324_608);
}

#[test]
fn size_list_accepts_an_empty_answer() {
    assert_eq!(parse_size_list(""), Ok(Vec::new()));
}

#[test]
fn size_list_rejects_a_line_without_a_size() {
    let (line, _) = line_error(parse_size_list("hello-2.12.3_1\n"));
    assert_eq!(line, 1);
}
