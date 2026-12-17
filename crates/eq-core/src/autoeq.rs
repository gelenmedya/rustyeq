//! Published corrections for what one listens on, and where to fetch them. Headphones: AutoEq
//! (https://github.com/jaakkopasanen/AutoEq, MIT). Loudspeakers: spinorama.org (https://github.com/spinorama-org/spinorama;
//! its measurement data is CC BY-NC-SA 4.0). Both write Equalizer APO's own format. Nothing of either ships with the app.

use crate::filter::Kind;
use crate::tone::Band;

/// No correction has more filters than this (AutoEq writes ten).
pub const MAX_FILTERS: usize = 20;
const RESULTS: &str = "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results";
/// The page that lists, for every model, the result AutoEq recommends.
pub const INDEX_URL: &str = "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results/README.md";
const SPEAKERS: &str = "https://raw.githubusercontent.com/spinorama-org/spinorama/main/datas/eq";
/// GitHub's listing of spinorama's folder of corrections: one folder per loudspeaker.
pub const SPEAKERS_INDEX_URL: &str = "https://api.github.com/repos/spinorama-org/spinorama/git/trees/main:datas/eq";

/// What a headphone needs to sound like the target: filters, and the preamp AutoEq worked out for them alone (the app
/// works out its own for correction and tone together).
#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    pub preamp_db: f32,
    pub bands: Vec<Band>,
    /// Whose measurement the file says it was computed from (spinorama's files say; AutoEq's do not).
    pub measured_by: Option<String>,
}

/// Reads a "... ParametricEQ.txt". Lines that are not a filter of a kind the app has, or are switched off, or do not
/// parse, are left out; a text with no filter at all (an error page, say) is an error.
pub fn parse_parametric(text: &str) -> Result<Correction, String> {
    let mut c = Correction { preamp_db: 0.0, bands: Vec::new(), measured_by: None };
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once(" computed from ") {
            c.measured_by = rest.strip_suffix(" data").map(|who| who.trim().to_owned()).filter(|who| !who.is_empty());
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |w: Option<&&str>| w.and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        let after = |key: &str| number(words.iter().position(|w| *w == key).and_then(|i| words.get(i + 1)));
        if words.first() == Some(&"Preamp:") {
            if let Some(v) = number(words.get(1)) {
                c.preamp_db = v.clamp(-30.0, 0.0);
            }
            continue;
        }
        if words.first() != Some(&"Filter") || !words.contains(&"ON") {
            continue;
        }
        let kinds = [("PK", Kind::Peak), ("LSC", Kind::LowShelf), ("LS", Kind::LowShelf), ("HSC", Kind::HighShelf), ("HS", Kind::HighShelf), ("HPQ", Kind::HighPass), ("HP", Kind::HighPass), ("LPQ", Kind::LowPass), ("LP", Kind::LowPass)];
        let kind = kinds.into_iter().find(|(code, _)| words.contains(code)).map(|(_, kind)| kind);
        let (Some(kind), Some(freq)) = (kind, after("Fc")) else { continue };
        // a pass has no gain and may leave its knee unsaid; everything else must say both
        let (gain_db, q) = if kind.is_pass() { (Some(0.0), after("Q").or(Some(0.71))) } else { (after("Gain"), after("Q")) };
        let (Some(gain_db), Some(q)) = (gain_db, q) else { continue };
        if c.bands.len() < MAX_FILTERS {
            c.bands.push(Band { kind, freq: freq.clamp(20.0, 20000.0), gain_db: gain_db.clamp(-20.0, 20.0), q: q.clamp(0.1, 20.0), role: None });
        }
    }
    if c.bands.is_empty() { Err("no filters in the text".into()) } else { Ok(c) }
}

/// No more points than this are kept of a measurement: enough for a line on the stage.
pub const MEASURED_POINTS: usize = 96;

/// Reads a model's `.csv` from AutoEq's results: how far the headphones' measured response is from the target they
/// are corrected towards, in dB over frequency (the `error_smoothed` column; `error` or `raw` if that is missing),
/// thinned to at most `MEASURED_POINTS` points.
pub fn parse_measurement(csv: &str) -> Result<Vec<(f32, f32)>, String> {
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split(',').map(str::trim).collect();
    let column = |name: &str| header.iter().position(|h| *h == name);
    let hz = column("frequency").ok_or("no frequency column")?;
    let db = column("error_smoothed").or_else(|| column("error")).or_else(|| column("raw")).ok_or("no response column")?;
    let all: Vec<(f32, f32)> = lines
        .filter_map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            let number = |i: usize| cells.get(i).and_then(|c| c.trim().parse::<f32>().ok()).filter(|v| v.is_finite());
            Some((number(hz)?, number(db)?))
        })
        .filter(|(hz, _)| (20.0..=20000.0).contains(hz))
        .collect();
    if all.len() < 2 {
        return Err("no measurement in the text".into());
    }
    let step = all.len().div_ceil(MEASURED_POINTS).max(1);
    Ok(all.iter().step_by(step).copied().collect())
}

/// One model in AutoEq's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Who measured it: the first part of the path ("oratory1990", "crinacle", ...).
    pub source: String,
    /// The model's folder under AutoEq's results, as it is spelled there; a loudspeaker's folder at spinorama.
    pub path: String,
    /// A loudspeaker from spinorama.org, not headphones from AutoEq.
    pub speakers: bool,
}

fn percent_decode(s: &str) -> String {
    let (bytes, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push(hi * 16 + lo);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Reads the list: every line of the form `- [Name](./source/.../Name)`.
pub fn parse_index(page: &str) -> Vec<Entry> {
    page.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("- [")?;
            let (name, link) = rest.split_once("](")?;
            let path = percent_decode(link.strip_suffix(')')?.strip_prefix("./")?);
            let mut parts = path.split('/');
            let source = parts.next()?.to_owned();
            // a model sits at least two folders down (source/category/model); other links on the page do not
            (parts.count() >= 2 && !name.is_empty()).then(|| Entry { name: name.to_owned(), source, path, speakers: false })
        })
        .collect()
}

impl Entry {
    /// Where the model's measurement is, beside its ParametricEQ file.
    pub fn csv_url(&self) -> String {
        let folder = self.path.rsplit('/').next().unwrap_or(&self.name);
        let path: Vec<String> = self.path.split('/').map(percent_encode).collect();
        format!("{RESULTS}/{}/{}", path.join("/"), percent_encode(&format!("{folder}.csv")))
    }

    /// Where the model's ParametricEQ file is.
    pub fn eq_url(&self) -> String {
        if self.speakers {
            return format!("{SPEAKERS}/{}/iir-autoeq.txt", percent_encode(&self.path));
        }
        let folder = self.path.rsplit('/').next().unwrap_or(&self.name);
        let path: Vec<String> = self.path.split('/').map(percent_encode).collect();
        format!("{RESULTS}/{}/{}", path.join("/"), percent_encode(&format!("{folder} ParametricEQ.txt")))
    }
}

/// Reads the loudspeakers out of GitHub's listing of spinorama's folder: every `"path"` in it is one.
pub fn parse_speaker_index(json: &str) -> Vec<Entry> {
    let mut list = Vec::new();
    let mut rest = json;
    while let Some(at) = rest.find("\"path\":\"") {
        rest = &rest[at + 8..];
        let (mut name, mut chars) = (String::new(), rest.char_indices());
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = Some(i);
                    break;
                }
                '\\' => match chars.next() {
                    Some((_, 'u')) => {
                        let hex: String = chars.by_ref().take(4).map(|(_, h)| h).collect();
                        name.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                    }
                    Some((_, other)) => name.push(other),
                    None => break,
                },
                c => name.push(c),
            }
        }
        let Some(end) = end else { break };
        rest = &rest[end..];
        if !name.is_empty() {
            list.push(Entry { path: name.clone(), name, source: "spinorama.org".into(), speakers: true });
        }
    }
    list
}

/// The models whose names hold every word of `query`, whatever the case, in the list's order.
pub fn search<'a>(list: &'a [Entry], query: &str, limit: usize) -> Vec<&'a Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    list.iter().filter(|e| { let name = e.name.to_lowercase(); words.iter().all(|w| name.contains(w)) }).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Kind;

    const HD650: &str = "Preamp: -6.1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70\nFilter 2: ON PK Fc 8800 Hz Gain 5.1 dB Q 1.42\nFilter 3: ON PK Fc 118 Hz Gain -3.1 dB Q 0.50\nFilter 4: ON PK Fc 37 Hz Gain 0.7 dB Q 3.96\nFilter 5: ON PK Fc 3169 Hz Gain -1.7 dB Q 3.89\nFilter 6: ON HSC Fc 10000 Hz Gain -2.1 dB Q 0.70\nFilter 7: ON PK Fc 1227 Hz Gain -1.2 dB Q 2.53\nFilter 8: ON PK Fc 2055 Hz Gain 1.2 dB Q 3.23\nFilter 9: ON PK Fc 587 Hz Gain 0.4 dB Q 1.19\nFilter 10: ON PK Fc 5332 Hz Gain -1.1 dB Q 5.75\n";

    #[test]
    fn a_parametric_file_is_read_as_autoeq_writes_it() {
        let c = parse_parametric(HD650).unwrap();
        assert_eq!(c.preamp_db, -6.1);
        assert_eq!(c.bands.len(), 10);
        let b = |i: usize| (c.bands[i].kind, c.bands[i].freq, c.bands[i].gain_db, c.bands[i].q);
        assert_eq!(b(0), (Kind::LowShelf, 105.0, 6.4, 0.70));
        assert_eq!(b(1), (Kind::Peak, 8800.0, 5.1, 1.42));
        assert_eq!(b(5), (Kind::HighShelf, 10000.0, -2.1, 0.70));
        assert!(c.bands.iter().all(|b| b.role.is_none()));
    }

    #[test]
    fn what_is_not_a_filter_we_know_is_left_out_and_nothing_at_all_is_an_error() {
        let odd = "Preamp: -3 dB\r\nFilter 1: OFF PK Fc 100 Hz Gain 9 dB Q 1\r\nFilter 2: ON NO Fc 50 Hz\r\nsomething else\r\nFilter 3: ON PK Fc 1e9 Hz Gain 99 dB Q 0\r\nFilter 4: ON PK Fc abc Hz Gain 1 dB Q 1\r\n";
        let c = parse_parametric(odd).unwrap();
        assert_eq!(c.bands.len(), 1, "a filter that is off, a kind we do not have, and nonsense are left out");
        assert_eq!((c.bands[0].freq, c.bands[0].gain_db, c.bands[0].q), (20000.0, 20.0, 0.1), "and wild numbers are brought in");
        assert_eq!(parse_parametric("Filter 1: ON PK Fc 100 Hz Gain 2 dB Q 1").unwrap().preamp_db, 0.0, "no preamp line is no preamp");
        assert!(parse_parametric("Preamp: -6 dB\n").is_err());
        assert!(parse_parametric("<html>404: Not Found</html>").is_err());
        let many: String = (0..40).map(|i| format!("Filter {i}: ON PK Fc 100 Hz Gain 1 dB Q 1\n")).collect();
        assert_eq!(parse_parametric(&many).unwrap().bands.len(), MAX_FILTERS);
    }

    #[test]
    fn the_list_of_models_is_read_from_the_results_page() {
        let page = "# Recommended\n\nThis list has 3 models.\n- [Sennheiser HD 650](./oratory1990/over-ear/Sennheiser%20HD%20650)\n- [1MORE Quad Driver](./crinacle/711%20in-ear/1MORE%20Quad%20Driver)\n- [Odd (2020) + thing](./Rtings/earbud/Odd%20%282020%29%20%2B%20thing)\n- [broken](nowhere\n- [Full index](./INDEX.md)\n";
        let list = parse_index(page);
        assert_eq!(list.len(), 3);
        assert_eq!((list[0].name.as_str(), list[0].source.as_str(), list[0].path.as_str()), ("Sennheiser HD 650", "oratory1990", "oratory1990/over-ear/Sennheiser HD 650"));
        assert_eq!(list[1].path, "crinacle/711 in-ear/1MORE Quad Driver");
        assert_eq!(list[2].path, "Rtings/earbud/Odd (2020) + thing");
        assert_eq!(
            list[0].eq_url(),
            "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results/oratory1990/over-ear/Sennheiser%20HD%20650/Sennheiser%20HD%20650%20ParametricEQ.txt"
        );
        assert!(list[2].eq_url().ends_with("/Odd%20%282020%29%20%2B%20thing/Odd%20%282020%29%20%2B%20thing%20ParametricEQ.txt"));
    }

    #[test]
    fn a_measurement_is_read_as_distance_from_the_target_and_thinned() {
        let head = "frequency,raw,smoothed,error,error_smoothed,equalization,parametric_eq,fixed_band_eq,equalized_raw,equalized_smoothed,target\n";
        let rows: String = (0..695).map(|i| format!("{:.2},-6.91,-6.92,-10.18,{:.2},6.00,6.11,2.77,-0.91,-0.92,3.27\n", 20.0 * 1000f32.powf(i as f32 / 694.0), -10.0 + i as f32 / 100.0)).collect();
        let m = parse_measurement(&format!("{head}{rows}")).unwrap();
        assert!(m.len() <= MEASURED_POINTS && m.len() > 80, "{}", m.len());
        assert_eq!(m[0], (20.0, -10.0), "the smoothed distance from the target, not the raw level");
        assert!(m.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(parse_measurement("frequency,raw\n100,1.5\nabc,2\n200,2.5\n99999,3\n").unwrap(), [(100.0, 1.5), (200.0, 2.5)], "raw when nothing better is there");
        assert!(parse_measurement("<html>404</html>").is_err() && parse_measurement("frequency,error\n100,1\n").is_err() && parse_measurement("").is_err());
        let list = parse_index("- [Sennheiser HD 650](./oratory1990/over-ear/Sennheiser%20HD%20650)\n");
        assert!(list[0].csv_url().ends_with("/oratory1990/over-ear/Sennheiser%20HD%20650/Sennheiser%20HD%20650.csv"));
    }

    #[test]
    fn a_loudspeakers_file_from_spinorama_is_read_too() {
        let text = "EQ for JBL 305P Mark ii computed from ErinsAudioCorner data\nPreference Score 4.86 with EQ 6.51\n\nPreamp: -2.8 dB\n\nFilter  1: ON LS Fc    51 Hz Gain +2.96 dB Q 1.27\nFilter  2: ON PK Fc   117 Hz Gain -0.68 dB Q 0.64\nFilter  3: ON HS Fc 12246 Hz Gain -1.48 dB Q 0.29\nFilter  4: ON HP Fc 30 Hz\nFilter  5: ON LPQ Fc 18000 Hz Q 1.2\n";
        let c = parse_parametric(text).unwrap();
        assert_eq!((c.preamp_db, c.measured_by.as_deref()), (-2.8, Some("ErinsAudioCorner")));
        let b = |i: usize| (c.bands[i].kind, c.bands[i].freq, c.bands[i].gain_db, c.bands[i].q);
        assert_eq!(b(0), (Kind::LowShelf, 51.0, 2.96, 1.27), "LS is a low shelf, and a plus sign is a number");
        assert_eq!(b(2), (Kind::HighShelf, 12246.0, -1.48, 0.29));
        assert_eq!((b(3), b(4)), ((Kind::HighPass, 30.0, 0.0, 0.71), (Kind::LowPass, 18000.0, 0.0, 1.2)), "passes have no gain, and the flattest knee unless they say");
        assert_eq!(parse_parametric(HD650).unwrap().measured_by, None, "AutoEq's files do not say who measured; its list does");
    }

    #[test]
    fn the_list_of_loudspeakers_is_read_from_githubs_answer() {
        let json = r#"{"sha":"d8","url":"https://api.github.com/x","tree":[{"path":"A-for-Ara FS1","mode":"040000","type":"tree","sha":"d7","url":"https://api.github.com/y"},{"path":"JBL 305P Mark ii","mode":"040000","type":"tree","sha":"aa","url":"u"},{"path":"Odd \"One\" \u00e9","mode":"040000","type":"tree","sha":"bb","url":"u"}],"truncated":false}"#;
        let list = parse_speaker_index(json);
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["A-for-Ara FS1", "JBL 305P Mark ii", "Odd \"One\" é"]);
        assert!(list.iter().all(|e| e.speakers && e.source == "spinorama.org"));
        assert_eq!(list[1].eq_url(), "https://raw.githubusercontent.com/spinorama-org/spinorama/main/datas/eq/JBL%20305P%20Mark%20ii/iir-autoeq.txt");
        assert!(parse_speaker_index("<html>rate limited</html>").is_empty() && parse_speaker_index("").is_empty());
        assert!(!parse_index("- [X](./a/over-ear/X)\n")[0].speakers);
    }

    #[test]
    fn a_model_is_found_by_any_of_its_words_in_any_case() {
        let list = parse_index("- [Sennheiser HD 650](./a/over-ear/Sennheiser%20HD%20650)\n- [Sennheiser HD 600](./a/over-ear/Sennheiser%20HD%20600)\n- [Sony WH-1000XM4](./a/over-ear/Sony%20WH-1000XM4)\n");
        let names = |q: &str| search(&list, q, 8).iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("hd 650"), ["Sennheiser HD 650"]);
        assert_eq!(names("SENN hd"), ["Sennheiser HD 650", "Sennheiser HD 600"]);
        assert_eq!(names("1000xm4"), ["Sony WH-1000XM4"]);
        assert!(names("").is_empty() && names("   ").is_empty() && names("zzz").is_empty());
        assert_eq!(search(&list, "s", 2).len(), 2, "no more than asked for");
    }
}
