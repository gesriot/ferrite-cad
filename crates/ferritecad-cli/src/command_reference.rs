// SPDX-License-Identifier: MIT
use crate::Cli;
use clap::CommandFactory;
use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn reference_matches_the_installed_commands() {
    let cli = Cli::command();
    let installed: BTreeSet<_> = cli
        .get_subcommands()
        .map(|command| command.get_name())
        .filter(|name| *name != "help")
        .collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli.md");
    let reference = fs::read_to_string(path).expect("CLI reference");
    let mut documented = BTreeSet::new();
    for (position, program) in reference.match_indices("ferritecad") {
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if reference[..position].ends_with(is_name) {
            continue;
        }
        let rest = &reference[position + program.len()..];
        if rest.starts_with(char::is_whitespace) {
            let word = rest
                .trim_start()
                .split(|c| !is_name(c))
                .next()
                .unwrap_or("");
            if !word.is_empty() && !word.starts_with('-') {
                documented.insert(word);
            }
        }
    }
    assert_eq!(installed, documented);
}
