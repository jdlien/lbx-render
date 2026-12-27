//! Printer resolutions. Bars and QR modules are whole printer dots wide, so a label looks
//! different on another printer.

/// Dots per inch of a printer named in a label, such as "Brother PT-P710BT".
pub(crate) fn dpi(name: Option<&str>) -> f64 {
    let name = name.unwrap_or("").trim().trim_start_matches("Brother ");
    // Some names say, such as "TD-2320D (300 dpi)".
    let stated = name.split_once('(').and_then(|(_, d)| {
        let d = d.split_once(" dpi")?.0.parse().ok()?;
        [203.0, 300.0, 600.0].contains(&d).then_some(d)
    });
    if let Some(d) = stated {
        return d;
    }
    let (family, model) = name.split_once('-').unwrap_or((name, ""));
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

#[cfg(test)]
mod tests {
    use super::dpi;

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
