//! Printer resolutions. Bars and QR modules are whole printer dots wide, so a label looks
//! different on another printer.

/// Dots per inch of a printer named in a label, such as "Brother PT-P710BT".
pub(crate) fn dpi(name: Option<&str>) -> f64 {
    let name = bare(name);
    // Some names say, such as "TD-2320D (300 dpi)".
    let stated = name.split_once('(').and_then(|(_, d)| {
        let d = d.split_once(" dpi")?.0.parse().ok()?;
        [203.0, 300.0, 600.0].contains(&d).then_some(d)
    });
    if let Some(d) = stated {
        return d;
    }
    let (family, model) = split(name);
    let starts = |list: &[&str]| list.iter().any(|m| model.starts_with(m));
    match family {
        "QL" | "MW" | "TP" => 300.0,
        "RJ" => 203.0,
        "TD" if starts(&["2030A", "2130", "2135", "451", "452", "455", "475"]) => 300.0,
        "TD" => 203.0,
        "PJ" if starts(&["822", "862"]) => 200.0,
        "PJ" => 300.0,
        "VC" => 313.0,
        "PT" if starts(&["36", "9", "P9", "E8", "D8", "E92"]) => 360.0,
        _ => 180.0,
    }
}

/// The shortest label a printer makes when the length is automatic, or 0 if that's shorter than its
/// margins. `None` if it prints on sheets, which always have the same length.
pub(crate) fn shortest(name: Option<&str>) -> Option<f64> {
    let (family, model) = split(bare(name));
    let starts = |list: &[&str]| list.iter().any(|m| model.starts_with(m));
    Some(match family {
        "PJ" | "MW" => return None,
        "PT" if starts(&["3600", "95", "96", "97", "98"]) => 142.0,
        "PT" if starts(&["D410", "D460", "D610", "E310", "E510", "E560"]) => 136.0,
        "PT" if starts(&["P300", "P320"]) => 708.0,
        "PT" if starts(&["N25"]) => 736.0,
        "QL" if starts(&["500", "55", "560", "650", "1050", "1060"]) => 708.0,
        "QL" if starts(&["11"]) => 720.0,
        "QL" if starts(&["21", "41"]) => 341.0,
        "QL" => 360.0,
        "RJ" if starts(&["2035", "2055", "3035", "3055"]) => 720.0,
        "RJ" => 340.0,
        "TD" if starts(&["421", "441", "4420D", "451", "4520D", "455"])
            && !starts(&["4215", "4415", "4555"]) =>
        {
            340.0
        }
        "TD" if starts(&["202", "203", "212", "213"]) => 170.0,
        "TD" if starts(&["4420T", "4520T", "465", "475"]) => 142.0,
        "TD" => 181.0,
        "TJ" if starts(&["40", "41"]) => 142.0,
        "TP" => 720.0,
        "VC" => 453.0,
        _ => 0.0,
    })
}

/// Whether it only prints on tape.
pub(crate) fn is_tape(name: Option<&str>) -> bool {
    split(bare(name)).0 == "PT"
}

fn bare(name: Option<&str>) -> &str {
    let name = name.unwrap_or("").trim();
    name.trim_start_matches("Brother ")
}

/// The family and the model, such as "PT" and "P710BT".
fn split(name: &str) -> (&str, &str) {
    name.split_once('-').unwrap_or((name, ""))
}

#[cfg(test)]
mod tests {
    use super::{dpi, shortest};

    #[test]
    fn shortest_labels() {
        for (name, length) in [
            ("Brother PT-P710BT", Some(0.0)),
            ("Brother PT-9500PC", Some(142.0)),
            ("Brother PT-D460BT", Some(136.0)),
            ("Brother QL-550", Some(708.0)),
            ("Brother QL-820NWB", Some(360.0)),
            ("Brother QL-1110NWB", Some(720.0)),
            ("Brother TD-4420DN", Some(340.0)),
            ("Brother TD-4420TN (203 dpi)", Some(142.0)),
            ("Brother TD-4425DN", Some(181.0)),
            ("Brother TD-4550DNWB", Some(340.0)),
            ("Brother TD-4555DNWB", Some(181.0)),
            ("Brother PJ-883", None),
        ] {
            assert_eq!(shortest(Some(name)), length, "{name}");
        }
    }

    #[test]
    fn resolutions() {
        for (name, d) in [
            ("Brother PT-P710BT", 180.0),
            ("Brother PT-D800W", 360.0),
            ("Brother PT-E920BT", 360.0),
            ("Brother PT-P910BT", 360.0),
            ("Brother PT-9500PC", 360.0),
            ("Brother PT-3600", 360.0),
            ("Brother QL-820NWB", 300.0),
            ("Brother TD-4420DN", 203.0),
            ("Brother TD-4520DN", 300.0),
            ("Brother TD-4420TN (203 dpi)", 203.0),
            ("Brother TD-4750TNWB (300 dpi)", 300.0),
            ("Brother TJ-4620TN (600 dpi)", 600.0),
            ("Brother PJ-862", 200.0),
            ("Brother PJ-883", 300.0),
            ("Brother VC-500W", 313.0),
            ("something (9 dpi)", 180.0),
        ] {
            assert_eq!(dpi(Some(name)), d, "{name}");
        }
        assert_eq!(dpi(None), 180.0);
    }
}
