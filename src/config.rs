use crate::{Map, Result};
use std::{collections::HashSet, fs, sync::LazyLock};

const DEFAULT_MAPS: &str = "astraeos\tAstraeos\t27026\tAstraeos_WP\tAstraeos_WP\t7787\t27016\tARK - Astraeos\nisland\tThe Island\t27027\tTheIsland_WP\tTheIsland_WP\t7797\t27017\tARK - TheIsland\nvalguero\tValguero\t27028\tValguero_WP\tValguero_WP\t7807\t27018\tARK - Valguero\n";

pub fn value(name: &str, default: &str) -> String {
    fs::read_to_string(format!("/etc/arkctl/{name}"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|_| default.into())
}
fn parse(text: &'static str) -> Result<Vec<Map>> {
    let mut names = HashSet::new();
    let mut ports = HashSet::new();
    let mut maps = Vec::new();
    for line in text.lines().filter(|s| !s.is_empty()) {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() != 8
            || !cols[0]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || cols[0].is_empty()
            || !names.insert(cols[0])
        {
            return Err("invalid or duplicate map configuration".into());
        }
        for field in [cols[3], cols[4]] {
            if field.is_empty()
                || !field
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err("invalid level/save name".into());
            }
        }
        let rcon: u16 = cols[2].parse()?;
        let game: u16 = cols[5].parse()?;
        let query: u16 = cols[6].parse()?;
        if [rcon, game, query].contains(&0)
            || !ports.insert(("tcp", rcon))
            || !ports.insert(("udp", game))
            || !ports.insert(("udp", query))
        {
            return Err("invalid or duplicate map ports".into());
        }
        maps.push(Map {
            name: cols[0],
            title: cols[1],
            rcon,
            level: cols[3],
            save_name: cols[4],
            game,
            query,
            session: cols[7],
        });
    }
    if maps.is_empty() || maps.len() > 64 {
        return Err("configure between one and 64 maps".into());
    }
    Ok(maps)
}
pub static MAP_CONFIG: LazyLock<Vec<Map>> = LazyLock::new(|| {
    // One bounded, immutable configuration is retained for the process lifetime.
    // Map handles stay Copy so background workers share no mutable config state.
    let text = match fs::read_to_string("/etc/arkctl/maps") {
        Ok(text) if text.len() <= 65536 => Box::leak(text.into_boxed_str()),
        Ok(_) => {
            eprintln!("arkctl: map configuration exceeds 64 KiB");
            std::process::exit(2);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DEFAULT_MAPS,
        Err(error) => {
            eprintln!("arkctl: cannot read maps: {error}");
            std::process::exit(2);
        }
    };
    parse(text).unwrap_or_else(|error| {
        eprintln!("arkctl: {error}");
        std::process::exit(2)
    })
});
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_dynamic_maps_and_rejects_duplicates() {
        assert_eq!(parse(DEFAULT_MAPS).unwrap().len(), 3);
        let extra = "scorched-earth\tScorched Earth\t27029\tScorchedEarth_WP\tScorchedEarth_WP\t7817\t27019\tScorched Earth";
        assert_eq!(parse(extra).unwrap()[0].name, "scorched-earth");
        assert!(parse("bad/../../name\tBad\t2\tBad\tBad\t3\t4\tBad").is_err());
        assert!(parse("one\tOne\t1\tOne\tOne\t2\t2\tOne").is_err());
    }
}
