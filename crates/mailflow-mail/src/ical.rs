//! Convites de reunião em `text/calendar` (RFC 5545/5546/6047, ADR 0004/0014).
//!
//! Leitor restrito: lê o evento principal do arquivo e só o que a tela mostra
//! ou a resposta precisa. O conteúdo vem de um e-mail, então tudo tem limite,
//! nada é executado e nenhum endereço é aberto. O que não é entendido é
//! ignorado; o `.eml` continua guardado.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, Offset, TimeZone};
use serde::{Deserialize, Serialize};

/// Arquivo maior que isso não é convite.
pub const MAX_ICS_BYTES: usize = 1024 * 1024;
const MAX_TEXT: usize = 500;
const MAX_UID: usize = 1000;
const MAX_ATTENDEES: usize = 200;
const MAX_EXDATES: usize = 1000;
/// Períodos (dias, semanas...) percorridos à procura da próxima ocorrência.
const MAX_PERIODS: u32 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Request,
    Cancel,
    Reply,
    /// Evento só informativo (sem METHOD, ou PUBLISH): não pede resposta.
    Publish,
    /// Alguém propõe outro horário a quem organiza.
    Counter,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Request => "request",
            Method::Cancel => "cancel",
            Method::Reply => "reply",
            Method::Publish => "publish",
            Method::Counter => "counter",
        }
    }

    /// ADD, REFRESH e DECLINECOUNTER não são tratados.
    fn parse(s: &str) -> Option<Method> {
        match s.trim().to_ascii_uppercase().as_str() {
            "REQUEST" => Some(Method::Request),
            "CANCEL" => Some(Method::Cancel),
            "REPLY" => Some(Method::Reply),
            "PUBLISH" => Some(Method::Publish),
            "COUNTER" => Some(Method::Counter),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Partstat {
    Accepted,
    Tentative,
    Declined,
}

impl Partstat {
    fn parse(s: &str) -> Option<Partstat> {
        match s.to_ascii_uppercase().as_str() {
            "ACCEPTED" => Some(Partstat::Accepted),
            "TENTATIVE" => Some(Partstat::Tentative),
            "DECLINED" => Some(Partstat::Declined),
            _ => None,
        }
    }

    fn ics(self) -> &'static str {
        match self {
            Partstat::Accepted => "ACCEPTED",
            Partstat::Tentative => "TENTATIVE",
            Partstat::Declined => "DECLINED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: Option<String>,
    pub email: String,
    pub partstat: Option<Partstat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Utc,
    /// Só a data (evento de dia inteiro).
    Date,
    /// Sem fuso: vale o horário de quem lê.
    Floating,
    Named(String),
}

/// Data e hora como escritas no arquivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct When {
    /// Segundos do relógio local do fuso (como se fosse UTC).
    pub local: i64,
    pub zone: Zone,
}

/// Um período de um VTIMEZONE (horário padrão ou de verão).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observance {
    onset: i64,
    from: i32,
    to: i32,
    yearly: Option<YearlyOnset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct YearlyOnset {
    month: u32,
    /// (ordinal, dia da semana); `None` = mesmo dia do mês do início.
    day: Option<(i8, u8)>,
    until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    freq: Freq,
    interval: u32,
    count: Option<u32>,
    until: Option<When>,
    /// (ordinal ou 0, dia da semana com segunda = 0).
    by_day: Vec<(i8, u8)>,
    by_month_day: Vec<i8>,
    by_month: Vec<u32>,
    by_set_pos: Vec<i16>,
    week_start: u8,
}

/// O evento principal de um arquivo de convite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub method: Method,
    pub uid: String,
    /// Ocorrência única de uma série alterada ou cancelada.
    pub recurrence_id: Option<When>,
    pub sequence: u32,
    /// Quando esta versão foi gerada (0 se ausente).
    pub dtstamp: i64,
    /// `STATUS:CANCELLED` no próprio evento.
    pub cancelled: bool,
    pub summary: String,
    pub location: String,
    pub organizer: Option<Person>,
    pub attendees: Vec<Person>,
    pub start: Option<When>,
    pub end: Option<When>,
    pub rule: Option<Rule>,
    pub exdates: Vec<When>,
    zones: BTreeMap<String, Vec<Observance>>,
}

// ---------------------------------------------------------------- leitura

struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Junta as linhas dobradas (RFC 5545 §3.1).
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match line.strip_prefix([' ', '\t']) {
            Some(rest) => {
                if let Some(last) = out.last_mut() {
                    last.push_str(rest);
                }
            }
            None => out.push(line.to_string()),
        }
    }
    out
}

fn parse_line(line: &str) -> Option<Prop> {
    let mut quoted = false;
    let mut cuts = Vec::new();
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => cuts.push(i),
            ':' if !quoted => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let mut pieces = Vec::new();
    let mut start = 0;
    for c in cuts {
        pieces.push(&line[start..c]);
        start = c + 1;
    }
    pieces.push(&line[start..colon]);
    let mut pieces = pieces.into_iter();
    let name = pieces.next()?.trim().to_ascii_uppercase();
    let params = pieces
        .filter_map(|p| {
            let (n, v) = p.split_once('=')?;
            Some((
                n.trim().to_ascii_uppercase(),
                v.trim().trim_matches('"').to_string(),
            ))
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: line[colon + 1..].to_string(),
    })
}

/// Texto numa linha só, sem caracteres de controle nem de direção, e limitado.
fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    for w in s
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|w| {
            w.chars()
                .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&w);
        if out.len() > max {
            break;
        }
    }
    let end = out.floor_char_boundary(max);
    out.truncate(end);
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(x) => out.push(x),
            None => {}
        }
    }
    out
}

fn mailto(value: &str) -> Option<String> {
    let v = value.trim();
    let v = match v.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("mailto:") => &v[7..],
        _ => v,
    };
    let v = v.trim();
    let (local, domain) = v.rsplit_once('@')?;
    let bad = |c: char| {
        c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | ':' | '"' | '@')
    };
    (v.len() <= 320
        && !local.is_empty()
        && !domain.is_empty()
        && !local.contains(bad)
        && !domain.contains(bad))
    .then(|| v.to_string())
}

fn person(p: &Prop) -> Option<Person> {
    // Exchange às vezes põe outra coisa no valor e o endereço em EMAIL=.
    let email = mailto(&p.value).or_else(|| p.param("EMAIL").and_then(mailto))?;
    Some(Person {
        name: p
            .param("CN")
            .map(|n| clean(n, 200))
            .filter(|n| !n.is_empty()),
        email,
        partstat: p.param("PARTSTAT").and_then(Partstat::parse),
    })
}

fn digits(s: &str) -> Option<i64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// `AAAAMMDD` ou `AAAAMMDDTHHMMSS[Z]`: (segundos, só data, UTC).
fn datetime(v: &str) -> Option<(i64, bool, bool)> {
    let v = v.trim();
    let (v, utc) = match v.strip_suffix(['Z', 'z']) {
        Some(r) => (r, true),
        None => (v, false),
    };
    if !v.is_ascii() || v.len() < 8 {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(
        digits(&v[..4])? as i32,
        digits(&v[4..6])? as u32,
        digits(&v[6..8])? as u32,
    )?;
    if v.len() == 8 {
        return Some((
            date.and_hms_opt(0, 0, 0)?.and_utc().timestamp(),
            true,
            false,
        ));
    }
    if v.len() != 15 || !matches!(v.as_bytes()[8], b'T' | b't') {
        return None;
    }
    let t = date.and_hms_opt(
        digits(&v[9..11])? as u32,
        digits(&v[11..13])? as u32,
        (digits(&v[13..15])? as u32).min(59),
    )?;
    Some((t.and_utc().timestamp(), false, utc))
}

fn when(p: &Prop, value: &str) -> Option<When> {
    let (local, date, utc) = datetime(value)?;
    let zone = if date {
        Zone::Date
    } else if utc {
        Zone::Utc
    } else {
        match p.param("TZID").map(str::trim).filter(|t| !t.is_empty()) {
            Some("UTC" | "Etc/UTC" | "GMT") => Zone::Utc,
            Some(t) => Zone::Named(clean(t, 200)),
            None => Zone::Floating,
        }
    };
    Some(When { local, zone })
}

/// `+HHMM[SS]` em segundos.
fn utc_offset(v: &str) -> Option<i32> {
    let v = v.trim();
    let (sign, rest) = match v.as_bytes().first()? {
        b'-' => (-1, &v[1..]),
        b'+' => (1, &v[1..]),
        _ => (1, v),
    };
    if !rest.is_ascii() || !matches!(rest.len(), 4 | 6) {
        return None;
    }
    let s = digits(&rest[..2])? * 3600
        + digits(&rest[2..4])? * 60
        + if rest.len() == 6 {
            digits(&rest[4..])?
        } else {
            0
        };
    (s <= 18 * 3600).then_some(sign * s as i32)
}

/// Duração em segundos (`PT1H30M`, `P1D`, `P2W`).
fn duration(v: &str) -> Option<i64> {
    let v = v.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut total, mut num) = (0i64, String::new());
    for c in v.chars() {
        if c.is_ascii_digit() && num.len() < 8 {
            num.push(c);
            continue;
        }
        if c == 'T' {
            continue;
        }
        let n: i64 = num.parse().ok()?;
        num.clear();
        total += n * match c {
            'W' => 7 * 86_400,
            'D' => 86_400,
            'H' => 3_600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
    }
    num.is_empty().then_some(total)
}

fn weekday(s: &str) -> Option<u8> {
    Some(match s {
        "MO" => 0,
        "TU" => 1,
        "WE" => 2,
        "TH" => 3,
        "FR" => 4,
        "SA" => 5,
        "SU" => 6,
        _ => return None,
    })
}

fn by_day(v: &str) -> Vec<(i8, u8)> {
    v.split(',')
        .filter_map(|d| {
            let d = d.trim();
            let at = d.len().checked_sub(2)?;
            let wd = weekday(d.get(at..)?)?;
            let nth = match &d[..at] {
                "" => 0,
                n => n.trim_start_matches('+').parse().ok()?,
            };
            Some((nth, wd))
        })
        .take(50)
        .collect()
}

fn list<T: std::str::FromStr>(v: &str) -> Vec<T> {
    v.split(',')
        .filter_map(|x| x.trim().trim_start_matches('+').parse().ok())
        .take(50)
        .collect()
}

fn parse_rule(value: &str, start: &When) -> Option<Rule> {
    let mut r = Rule {
        freq: Freq::Daily,
        interval: 1,
        count: None,
        until: None,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: 0,
    };
    let mut freq = None;
    for kv in value.trim().to_ascii_uppercase().split(';') {
        let Some((k, v)) = kv.split_once('=') else {
            continue;
        };
        match k {
            "FREQ" => {
                freq = match v {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    _ => None,
                }
            }
            "INTERVAL" => r.interval = v.parse().ok().filter(|n| (1..=1000).contains(n))?,
            "COUNT" => r.count = v.parse().ok(),
            "UNTIL" => {
                let (local, date, utc) = datetime(v)?;
                r.until = Some(When {
                    // Só a data: vale até o fim do dia.
                    local: if date { local + 86_399 } else { local },
                    zone: if utc { Zone::Utc } else { start.zone.clone() },
                });
            }
            "BYDAY" => r.by_day = by_day(v),
            "BYMONTHDAY" => r.by_month_day = list(v),
            "BYMONTH" => r.by_month = list(v),
            "BYSETPOS" => r.by_set_pos = list(v),
            "WKST" => r.week_start = weekday(v).unwrap_or(0),
            _ => {}
        }
    }
    r.freq = freq?;
    Some(r)
}

#[derive(Default)]
struct Draft {
    uid: Option<String>,
    props: Vec<Prop>,
}

/// Lê o arquivo e devolve o evento principal. `hint` é o `method=` do
/// Content-Type, usado quando o arquivo não traz METHOD. `None` se não houver
/// evento utilizável.
pub fn parse(bytes: &[u8], hint: Option<&str>) -> Option<Event> {
    if bytes.len() > MAX_ICS_BYTES {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut stack: Vec<String> = Vec::new();
    let mut method: Option<String> = None;
    let mut events: Vec<Draft> = Vec::new();
    let mut zones: BTreeMap<String, Vec<Observance>> = BTreeMap::new();
    let (mut tzid, mut observances) = (None, Vec::new());
    let mut obs: Vec<Prop> = Vec::new();
    for line in unfold(text.trim_start_matches('\u{feff}')) {
        let Some(p) = parse_line(&line) else {
            continue;
        };
        match p.name.as_str() {
            "BEGIN" => {
                let name = p.value.trim().to_ascii_uppercase();
                match name.as_str() {
                    "VEVENT" if events.len() < 100 => events.push(Draft::default()),
                    "VTIMEZONE" => (tzid, observances) = (None, Vec::new()),
                    "STANDARD" | "DAYLIGHT" => obs.clear(),
                    _ => {}
                }
                stack.push(name);
                if stack.len() > 10 {
                    return None;
                }
                continue;
            }
            "END" => {
                match stack.pop().as_deref() {
                    Some("VTIMEZONE") => {
                        if let Some(id) = tzid.take()
                            && !observances.is_empty()
                        {
                            zones.insert(id, std::mem::take(&mut observances));
                        }
                    }
                    Some("STANDARD" | "DAYLIGHT") if observances.len() < 500 => {
                        observances.extend(observance(&obs));
                    }
                    _ => {}
                }
                continue;
            }
            _ => {}
        }
        match stack.last().map(String::as_str) {
            Some("VCALENDAR") if p.name == "METHOD" => method = Some(p.value),
            Some("VTIMEZONE") if p.name == "TZID" => tzid = Some(clean(&p.value, 200)),
            Some("STANDARD" | "DAYLIGHT") if obs.len() < 50 => obs.push(p),
            Some("VEVENT") => {
                if let Some(e) = events.last_mut()
                    && e.props.len() < 2000
                {
                    if p.name == "UID" {
                        e.uid = Some(clean(&unescape(&p.value), MAX_UID));
                    }
                    e.props.push(p);
                }
            }
            _ => {}
        }
    }
    let method = match method.as_deref().or(hint) {
        Some(m) => Method::parse(m)?,
        None => Method::Publish,
    };
    // A série inteira vem antes das exceções que o mesmo arquivo trouxer.
    let is_exception = |d: &Draft| d.props.iter().any(|p| p.name == "RECURRENCE-ID");
    let draft = events
        .iter()
        .find(|d| !is_exception(d))
        .or(events.first())?;
    build(method, draft, zones)
}

fn observance(props: &[Prop]) -> Option<Observance> {
    let get = |n: &str| props.iter().find(|p| p.name == n);
    let (onset, ..) = datetime(&get("DTSTART")?.value)?;
    let yearly = get("RRULE").and_then(|p| {
        let start = When {
            local: onset,
            zone: Zone::Floating,
        };
        let r = parse_rule(&p.value, &start)?;
        let day = naive(onset)?.date();
        (r.freq == Freq::Yearly).then(|| YearlyOnset {
            month: r.by_month.first().copied().unwrap_or(day.month()),
            day: r.by_day.first().copied().filter(|(n, _)| *n != 0),
            until: r.until.map(|u| u.local),
        })
    });
    Some(Observance {
        onset,
        from: utc_offset(&get("TZOFFSETFROM")?.value)?,
        to: utc_offset(&get("TZOFFSETTO")?.value)?,
        yearly,
    })
}

fn build(method: Method, d: &Draft, mut zones: BTreeMap<String, Vec<Observance>>) -> Option<Event> {
    let get = |n: &str| d.props.iter().find(|p| p.name == n);
    let at = |n: &str| get(n).and_then(|p| when(p, &p.value));
    let text = |n: &str| {
        get(n)
            .map(|p| clean(&unescape(&p.value), MAX_TEXT))
            .unwrap_or_default()
    };
    let uid = d.uid.clone().filter(|u| !u.is_empty())?;
    let start = at("DTSTART");
    if start.is_none() && matches!(method, Method::Request | Method::Publish | Method::Counter) {
        return None;
    }
    let end = at("DTEND").or_else(|| {
        let s = start.clone()?;
        let secs = get("DURATION")
            .and_then(|p| duration(&p.value))
            .unwrap_or(if s.zone == Zone::Date { 86_400 } else { 0 });
        Some(When {
            local: s.local.checked_add(secs)?,
            zone: s.zone,
        })
    });
    let rule = start
        .as_ref()
        .and_then(|s| get("RRULE").and_then(|p| parse_rule(&p.value, s)));
    let exdates: Vec<When> = d
        .props
        .iter()
        .filter(|p| p.name == "EXDATE")
        .flat_map(|p| p.value.split(',').filter_map(|v| when(p, v)))
        .take(MAX_EXDATES)
        .collect();
    let recurrence_id = at("RECURRENCE-ID");
    let used: Vec<&When> = [&start, &end, &recurrence_id]
        .into_iter()
        .flatten()
        .chain(&exdates)
        .collect();
    zones.retain(|id, _| used.iter().any(|w| w.zone == Zone::Named(id.clone())));
    Some(Event {
        method,
        uid,
        sequence: get("SEQUENCE")
            .and_then(|p| p.value.trim().parse().ok())
            .unwrap_or(0),
        dtstamp: get("DTSTAMP")
            .and_then(|p| datetime(&p.value))
            .map(|(t, ..)| t)
            .unwrap_or(0),
        cancelled: get("STATUS").is_some_and(|p| p.value.trim().eq_ignore_ascii_case("CANCELLED")),
        summary: text("SUMMARY"),
        location: text("LOCATION"),
        organizer: get("ORGANIZER").and_then(person),
        attendees: d
            .props
            .iter()
            .filter(|p| p.name == "ATTENDEE")
            .filter_map(person)
            .take(MAX_ATTENDEES)
            .collect(),
        start,
        end,
        rule,
        exdates,
        recurrence_id,
        zones,
    })
}

// ---------------------------------------------------------------- horários

fn naive(local: i64) -> Option<NaiveDateTime> {
    DateTime::from_timestamp(local, 0).map(|d| d.naive_utc())
}

/// Horário do relógio deste computador -> UTC.
fn machine_utc(local: i64) -> i64 {
    let Some(n) = naive(local) else {
        return local;
    };
    let offset = match Local.offset_from_local_datetime(&n) {
        chrono::LocalResult::Single(o) | chrono::LocalResult::Ambiguous(o, _) => o,
        // Hora que não existe (entrada do horário de verão).
        chrono::LocalResult::None => Local.offset_from_utc_datetime(&n),
    };
    local - i64::from(offset.fix().local_minus_utc())
}

fn days_in_month(y: i32, m: u32) -> Option<u32> {
    let first = NaiveDate::from_ymd_opt(y, m, 1)?;
    let next = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)?
    };
    Some((next - first).num_days() as u32)
}

/// O `nth` dia da semana do mês (negativo conta do fim).
fn nth_weekday(y: i32, m: u32, nth: i8, wd: u8) -> Option<NaiveDate> {
    let n = days_in_month(y, m)?;
    let first = NaiveDate::from_ymd_opt(y, m, 1)?
        .weekday()
        .num_days_from_monday();
    let lead = (7 + u32::from(wd) - first) % 7 + 1;
    let day = if nth > 0 {
        lead + 7 * (nth as u32 - 1)
    } else {
        let last = lead + 7 * ((n - lead) / 7);
        last.checked_sub(7 * (u32::from(nth.unsigned_abs()) - 1))?
    };
    (1..=n)
        .contains(&day)
        .then(|| NaiveDate::from_ymd_opt(y, m, day))
        .flatten()
}

impl Observance {
    /// Última vez que este período começou, até `local`.
    fn last_onset(&self, local: i64) -> Option<i64> {
        if local < self.onset {
            return None;
        }
        let Some(y) = &self.yearly else {
            return Some(self.onset);
        };
        let start = naive(self.onset)?;
        let year = naive(local)?.year();
        [year, year - 1]
            .into_iter()
            .filter_map(|yr| {
                let date = match y.day {
                    Some((n, wd)) => nth_weekday(yr, y.month, n, wd)?,
                    None => NaiveDate::from_ymd_opt(yr, y.month, start.day())?,
                };
                Some(date.and_time(start.time()).and_utc().timestamp())
            })
            .find(|t| *t <= local && *t >= self.onset && y.until.is_none_or(|u| *t <= u))
            .or(Some(self.onset))
    }
}

/// Uma ocorrência, em segundos Unix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occurrence {
    pub start: i64,
    pub end: i64,
}

impl Event {
    /// Converte para UTC. Fuso com nome usa a definição que vem no convite;
    /// sem ela, o relógio deste computador ([`Event::assumes_zone`]).
    pub fn utc(&self, w: &When) -> i64 {
        match &w.zone {
            Zone::Utc => w.local,
            Zone::Date | Zone::Floating => machine_utc(w.local),
            Zone::Named(id) => match self.zones.get(id) {
                Some(list) => {
                    let offset = list
                        .iter()
                        .filter_map(|o| Some((o.last_onset(w.local)?, o.to)))
                        .max_by_key(|(t, _)| *t)
                        .map(|(_, to)| to)
                        .or_else(|| list.iter().min_by_key(|o| o.onset).map(|o| o.from))
                        .unwrap_or(0);
                    w.local - i64::from(offset)
                }
                None => machine_utc(w.local),
            },
        }
    }

    /// O convite cita um fuso que ele não define: o horário mostrado supõe o
    /// fuso deste computador.
    pub fn assumes_zone(&self) -> bool {
        matches!(&self.start, Some(When { zone: Zone::Named(id), .. }) if !self.zones.contains_key(id))
    }

    pub fn all_day(&self) -> bool {
        matches!(&self.start, Some(w) if w.zone == Zone::Date)
    }

    /// Próxima ocorrência que ainda não terminou em `now` (ou a última, se a
    /// série acabou). `skip` são inícios substituídos por outra mensagem.
    pub fn occurrence(&self, now: i64, skip: &[i64]) -> Option<Occurrence> {
        let start = self.start.as_ref()?;
        let len = match &self.end {
            Some(e) if e.zone == start.zone => e.local - start.local,
            Some(e) => self.utc(e) - self.utc(start),
            None => 0,
        }
        .max(0);
        let one = |local: i64| {
            let at = |l: i64| {
                self.utc(&When {
                    local: l,
                    zone: start.zone.clone(),
                })
            };
            Occurrence {
                start: at(local),
                end: at(local + len),
            }
        };
        let first = one(start.local);
        let Some(rule) = &self.rule else {
            return Some(first);
        };
        let out: Vec<i64> = self
            .exdates
            .iter()
            .map(|x| self.utc(x))
            .chain(skip.iter().copied())
            .collect();
        let until = rule.until.as_ref().map(|u| self.utc(u));
        let (mut seen, mut last) = (0u32, None);
        'series: for i in 0..MAX_PERIODS {
            let Some(days) = rule.period(start.local, i) else {
                break;
            };
            for local in days {
                if local < start.local {
                    continue;
                }
                let o = one(local);
                seen += 1;
                if until.is_some_and(|u| o.start > u) || rule.count.is_some_and(|c| seen > c) {
                    break 'series;
                }
                if out.contains(&o.start) {
                    continue;
                }
                if o.end > now {
                    return Some(o);
                }
                last = Some(o);
            }
        }
        last.or(Some(first))
    }

    /// Descrição curta da repetição.
    pub fn rule_text(&self) -> Option<String> {
        self.rule
            .as_ref()
            .zip(self.start.as_ref())
            .and_then(|(r, s)| r.describe(s))
    }
}

impl Rule {
    /// Inícios (relógio local) do período de número `i`, em ordem.
    fn period(&self, start: i64, i: u32) -> Option<Vec<i64>> {
        let s = naive(start)?;
        let step = i.checked_mul(self.interval)?;
        let wd = |d: NaiveDate| d.weekday().num_days_from_monday() as u8;
        let in_month =
            |d: &NaiveDate| self.by_month.is_empty() || self.by_month.contains(&d.month());
        let mut days: Vec<NaiveDate> = match self.freq {
            Freq::Daily => {
                let d = s.date().checked_add_days(Days::new(step.into()))?;
                let ok = in_month(&d)
                    && (self.by_day.is_empty() || self.by_day.iter().any(|x| x.1 == wd(d)))
                    && (self.by_month_day.is_empty()
                        || self.by_month_day.contains(&(d.day() as i8)));
                if ok { vec![d] } else { Vec::new() }
            }
            Freq::Weekly => {
                let back = (7 + wd(s.date()) - self.week_start) % 7;
                let week = s
                    .date()
                    .checked_sub_days(Days::new(back.into()))?
                    .checked_add_days(Days::new(7 * u64::from(step)))?;
                (0..7)
                    .filter_map(|k| week.checked_add_days(Days::new(k)))
                    .filter(in_month)
                    .filter(|d| {
                        if self.by_day.is_empty() {
                            wd(*d) == wd(s.date())
                        } else {
                            self.by_day.iter().any(|x| x.1 == wd(*d))
                        }
                    })
                    .collect()
            }
            Freq::Monthly => {
                let months = s.year() * 12 + s.month0() as i32 + i32::try_from(step).ok()?;
                let (y, m) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
                days_in_month(y, m)?;
                if self.by_month.is_empty() || self.by_month.contains(&m) {
                    self.month_days(y, m, s.day())
                } else {
                    Vec::new()
                }
            }
            Freq::Yearly => {
                let y = s.year().checked_add(i32::try_from(step).ok()?)?;
                days_in_month(y, 1)?;
                let months = if self.by_month.is_empty() {
                    vec![s.month()]
                } else {
                    self.by_month.clone()
                };
                months
                    .into_iter()
                    .flat_map(|m| self.month_days(y, m, s.day()))
                    .collect()
            }
        };
        days.sort_unstable();
        days.dedup();
        if !self.by_set_pos.is_empty() {
            let n = days.len() as i32;
            let mut pick: Vec<i32> = self
                .by_set_pos
                .iter()
                .map(|p| i32::from(*p))
                .map(|p| if p > 0 { p - 1 } else { n + p })
                .filter(|k| (0..n).contains(k))
                .collect();
            pick.sort_unstable();
            pick.dedup();
            days = pick.into_iter().map(|k| days[k as usize]).collect();
        }
        Some(
            days.into_iter()
                .map(|d| d.and_time(s.time()).and_utc().timestamp())
                .collect(),
        )
    }

    fn month_days(&self, y: i32, m: u32, start_day: u32) -> Vec<NaiveDate> {
        let Some(n) = days_in_month(y, m) else {
            return Vec::new();
        };
        let wd = |d: NaiveDate| d.weekday().num_days_from_monday() as u8;
        if !self.by_month_day.is_empty() {
            return self
                .by_month_day
                .iter()
                .filter_map(|d| {
                    let day = if *d > 0 {
                        *d as u32
                    } else {
                        (n + 1).checked_sub(u32::from(d.unsigned_abs()))?
                    };
                    NaiveDate::from_ymd_opt(y, m, day)
                })
                .filter(|d| self.by_day.is_empty() || self.by_day.iter().any(|x| x.1 == wd(*d)))
                .collect();
        }
        if self.by_day.is_empty() {
            return NaiveDate::from_ymd_opt(y, m, start_day)
                .into_iter()
                .collect();
        }
        self.by_day
            .iter()
            .flat_map(|&(nth, w)| -> Vec<NaiveDate> {
                if nth != 0 {
                    nth_weekday(y, m, nth, w).into_iter().collect()
                } else {
                    (1..=n)
                        .filter_map(|d| NaiveDate::from_ymd_opt(y, m, d))
                        .filter(|d| wd(*d) == w)
                        .collect()
                }
            })
            .collect()
    }

    fn describe(&self, start: &When) -> Option<String> {
        const DAYS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
        let (one, many) = match self.freq {
            Freq::Daily => ("Todo dia", "dias"),
            Freq::Weekly => ("Toda semana", "semanas"),
            Freq::Monthly => ("Todo mês", "meses"),
            Freq::Yearly => ("Todo ano", "anos"),
        };
        let mut out = match self.interval {
            1 => one.to_string(),
            n => format!("A cada {n} {many}"),
        };
        let s = naive(start.local)?;
        if self.freq == Freq::Weekly {
            let mut days: Vec<u8> = self.by_day.iter().map(|d| d.1).collect();
            if days.is_empty() {
                days.push(s.weekday().num_days_from_monday() as u8);
            }
            days.sort_unstable();
            days.dedup();
            out += if days == [0, 1, 2, 3, 4] {
                ", de seg a sex".to_string()
            } else {
                let names: Vec<_> = days.iter().map(|d| DAYS[usize::from(*d)]).collect();
                format!(", {}", names.join(", "))
            }
            .as_str();
        }
        if let Some(c) = self.count {
            out += &format!(", {c} vezes");
        } else if let Some(u) = &self.until {
            out += &format!(", até {}", naive(u.local)?.format("%d/%m/%Y"));
        }
        Some(out)
    }
}

// ---------------------------------------------------------------- resposta

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Dobra em 75 bytes sem partir caracteres (RFC 5545 §3.1).
fn fold(line: &str, out: &mut String) {
    let mut rest = line;
    let mut room = 75;
    while rest.len() > room {
        let cut = rest.floor_char_boundary(room);
        out.push_str(&rest[..cut]);
        out.push_str("\r\n ");
        rest = &rest[cut..];
        room = 74;
    }
    out.push_str(rest);
    out.push_str("\r\n");
}

fn stamp(t: i64) -> String {
    naive(t)
        .map(|n| n.format("%Y%m%dT%H%M%SZ").to_string())
        .unwrap_or_default()
}

impl Event {
    /// `NOME[;VALUE=DATE]:valor`, sempre em UTC quando há hora (assim não
    /// depende de definir o fuso na resposta).
    fn write_when(&self, name: &str, w: &When) -> Option<String> {
        Some(match w.zone {
            Zone::Date => format!("{name};VALUE=DATE:{}", naive(w.local)?.format("%Y%m%d")),
            _ => format!("{name}:{}", stamp(self.utc(w))),
        })
    }

    /// Resposta iTIP (RFC 5546 §3.2.3): só o participante que responde.
    /// `None` se o convite não tem organizador a quem responder.
    pub fn reply(
        &self,
        me: &str,
        name: Option<&str>,
        answer: Partstat,
        now: i64,
    ) -> Option<String> {
        let organizer = self.organizer.as_ref()?;
        let me = mailto(me)?;
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_string(),
            "PRODID:-//MailFlow//MailFlow//PT".into(),
            "VERSION:2.0".into(),
            "METHOD:REPLY".into(),
            "BEGIN:VEVENT".into(),
            format!("UID:{}", escape(&self.uid)),
            format!("DTSTAMP:{}", stamp(now)),
            format!("SEQUENCE:{}", self.sequence),
            format!("ORGANIZER:mailto:{}", organizer.email),
        ];
        // Aspas não podem aparecer no valor de um parâmetro.
        let cn = name
            .map(|n| clean(n, 200).replace('"', "'"))
            .filter(|n| !n.is_empty())
            .map(|n| format!(";CN=\"{n}\""))
            .unwrap_or_default();
        lines.push(format!(
            "ATTENDEE;PARTSTAT={}{cn}:mailto:{me}",
            answer.ics()
        ));
        for (n, w) in [
            ("RECURRENCE-ID", &self.recurrence_id),
            ("DTSTART", &self.start),
            ("DTEND", &self.end),
        ] {
            lines.extend(w.as_ref().and_then(|w| self.write_when(n, w)));
        }
        if !self.summary.is_empty() {
            lines.push(format!("SUMMARY:{}", escape(&self.summary)));
        }
        lines.push("END:VEVENT".into());
        lines.push("END:VCALENDAR".into());
        let mut out = String::new();
        for l in &lines {
            fold(l, &mut out);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> i64 {
        datetime(s).unwrap().0
    }

    const SP: &str = "BEGIN:VTIMEZONE\r\nTZID:America/Sao_Paulo\r\nBEGIN:STANDARD\r\n\
        DTSTART:19700101T000000\r\nTZOFFSETFROM:-0300\r\nTZOFFSETTO:-0300\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    /// Como o Outlook escreve o fuso de Nova York.
    const NY: &str = "BEGIN:VTIMEZONE\r\nTZID:Eastern Standard Time\r\nBEGIN:STANDARD\r\n\
        DTSTART:16010101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\n\
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\n\
        DTSTART:16010101T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\n\
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

    fn cal(method: &str, zone: &str, body: &str) -> Option<Event> {
        let m = if method.is_empty() {
            String::new()
        } else {
            format!("METHOD:{method}\r\n")
        };
        parse(
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{m}{zone}BEGIN:VEVENT\r\nUID:u1@x.org\r\n{body}\
                 END:VEVENT\r\nEND:VCALENDAR\r\n"
            )
            .as_bytes(),
            None,
        )
    }

    #[test]
    fn reads_a_request() {
        let e = cal(
            "REQUEST",
            SP,
            "DTSTAMP:20261218T120000Z\r\nSEQUENCE:2\r\nDTSTART;TZID=America/Sao_Paulo:20261221T140000\r\n\
             DTEND;TZID=America/Sao_Paulo:20261221T150000\r\nSUMMARY:Revisão\\, parte 2\\; com \r\n  a equipe\r\n\
             LOCATION:Sala 1\\nBloco B\r\nORGANIZER;CN=\"Silva; Ana\":MAILTO:ana@x.org\r\n\
             ATTENDEE;CN=Eu;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:eu@x.org\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:bia@x.org\r\nATTENDEE:invalido\r\n\
             BEGIN:VALARM\r\nSUMMARY:alarme\r\nEND:VALARM\r\n",
        )
        .unwrap();
        assert_eq!((e.method, e.sequence), (Method::Request, 2));
        assert_eq!(e.summary, "Revisão, parte 2; com a equipe");
        assert_eq!(e.location, "Sala 1 Bloco B");
        let o = e.organizer.clone().unwrap();
        assert_eq!(
            (o.name.as_deref(), o.email.as_str()),
            (Some("Silva; Ana"), "ana@x.org")
        );
        assert_eq!(e.attendees.len(), 2);
        assert_eq!(e.attendees[0].partstat, None);
        assert_eq!(e.attendees[1].partstat, Some(Partstat::Accepted));
        assert_eq!(
            e.occurrence(0, &[]),
            Some(Occurrence {
                start: ts("20261221T170000Z"),
                end: ts("20261221T180000Z")
            })
        );
        assert!(!e.assumes_zone() && !e.all_day());
        // Passa pelo JSON guardado no banco sem perder nada.
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), e);
    }

    #[test]
    fn timezone_rules_follow_daylight_saving() {
        let at = |d: &str| {
            cal(
                "REQUEST",
                NY,
                &format!("DTSTART;TZID=Eastern Standard Time:{d}\r\n"),
            )
            .unwrap()
            .occurrence(0, &[])
            .unwrap()
            .start
        };
        assert_eq!(at("20260115T100000"), ts("20260115T150000Z"), "inverno");
        assert_eq!(at("20260715T100000"), ts("20260715T140000Z"), "verão");
        assert_eq!(at("20260308T030000"), ts("20260308T070000Z"), "virada");
        assert_eq!(at("20261101T030000"), ts("20261101T080000Z"), "volta");
        // Fuso citado e não definido: usa o relógio local e avisa.
        let e = cal("REQUEST", "", "DTSTART;TZID=Marte:20260115T100000\r\n").unwrap();
        assert!(e.assumes_zone());
    }

    #[test]
    fn all_day_and_duration() {
        let e = cal("REQUEST", "", "DTSTART;VALUE=DATE:20261224\r\n").unwrap();
        assert!(e.all_day());
        let o = e.occurrence(0, &[]).unwrap();
        assert_eq!(o.start, machine_utc(ts("20261224")));
        assert_eq!(o.end, machine_utc(ts("20261225")));
        let e = cal(
            "REQUEST",
            "",
            "DTSTART:20261224T100000Z\r\nDURATION:PT1H30M\r\n",
        )
        .unwrap();
        let o = e.occurrence(0, &[]).unwrap();
        assert_eq!(o.end - o.start, 5400);
    }

    #[test]
    fn recurrence_finds_the_next_occurrence() {
        let next = |start: &str, rule: &str, now: &str| {
            let e = cal(
                "REQUEST",
                "",
                &format!("DTSTART:{start}\r\nDURATION:PT1H\r\n{rule}\r\n"),
            )
            .unwrap();
            stamp(e.occurrence(ts(now), &[]).unwrap().start)
        };
        // 21/12/2026 é segunda.
        let s = "20261221T100000Z";
        let now = "20261223T120000Z";
        for (rule, want) in [
            ("RRULE:FREQ=DAILY", "20261224T100000Z"),
            ("RRULE:FREQ=DAILY;INTERVAL=3", "20261224T100000Z"),
            ("RRULE:FREQ=WEEKLY", "20261228T100000Z"),
            ("RRULE:FREQ=WEEKLY;BYDAY=MO,FR", "20261225T100000Z"),
            ("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO", "20270104T100000Z"),
            ("RRULE:FREQ=MONTHLY", "20270121T100000Z"),
            ("RRULE:FREQ=MONTHLY;BYDAY=3MO", "20270118T100000Z"),
            ("RRULE:FREQ=MONTHLY;BYDAY=-1FR", "20261225T100000Z"),
            (
                "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
                "20261231T100000Z",
            ),
            ("RRULE:FREQ=MONTHLY;BYMONTHDAY=-1", "20261231T100000Z"),
            ("RRULE:FREQ=YEARLY", "20271221T100000Z"),
            // Série encerrada: fica a última.
            ("RRULE:FREQ=DAILY;COUNT=2", "20261222T100000Z"),
            (
                "RRULE:FREQ=DAILY;UNTIL=20261222T100000Z",
                "20261222T100000Z",
            ),
            (
                "RRULE:FREQ=DAILY\r\nEXDATE:20261224T100000Z,20261225T100000Z",
                "20261226T100000Z",
            ),
            // Frequência não tratada: só a primeira data.
            ("RRULE:FREQ=HOURLY", "20261221T100000Z"),
        ] {
            assert_eq!(next(s, rule, now), want, "{rule}");
        }
        // Dia 31 pula os meses curtos.
        assert_eq!(
            next("20270131T100000Z", "RRULE:FREQ=MONTHLY", "20270201T000000Z"),
            "20270331T100000Z"
        );
        // A hora local se mantém quando o horário de verão muda.
        let e = cal(
            "REQUEST",
            NY,
            "DTSTART;TZID=Eastern Standard Time:20260302T100000\r\nRRULE:FREQ=WEEKLY\r\n",
        )
        .unwrap();
        assert_eq!(
            stamp(e.occurrence(ts("20260310T000000Z"), &[]).unwrap().start),
            "20260316T140000Z"
        );
        // Ocorrência movida por outra mensagem é pulada.
        assert_eq!(
            stamp(
                e.occurrence(ts("20260310T000000Z"), &[ts("20260316T140000Z")])
                    .unwrap()
                    .start
            ),
            "20260323T140000Z"
        );
    }

    #[test]
    fn rule_text_is_readable() {
        let t = |rule: &str| {
            cal(
                "REQUEST",
                "",
                &format!("DTSTART:20261221T100000Z\r\n{rule}\r\n"),
            )
            .unwrap()
            .rule_text()
        };
        assert_eq!(t("X:y"), None);
        assert_eq!(
            t("RRULE:FREQ=WEEKLY;BYDAY=FR,MO").as_deref(),
            Some("Toda semana, seg, sex")
        );
        assert_eq!(
            t("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;UNTIL=20270131").as_deref(),
            Some("Toda semana, de seg a sex, até 31/01/2027")
        );
        assert_eq!(
            t("RRULE:FREQ=MONTHLY;INTERVAL=2;COUNT=5").as_deref(),
            Some("A cada 2 meses, 5 vezes")
        );
    }

    #[test]
    fn series_comes_before_its_exceptions() {
        let raw = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:u\r\n\
            RECURRENCE-ID:20261228T100000Z\r\nDTSTART:20261228T120000Z\r\nSUMMARY:x\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:u\r\nDTSTART:20261221T100000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:serie\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n";
        let e = parse(raw.as_bytes(), None).unwrap();
        assert_eq!(e.summary, "serie");
    }

    #[test]
    fn hostile_or_useless_input_is_refused_or_harmless() {
        assert_eq!(parse(b"", None), None);
        assert_eq!(parse(&[0xff; 5000], None), None);
        assert_eq!(parse(&vec![b'A'; MAX_ICS_BYTES + 1], None), None);
        assert_eq!(parse("BEGIN:X\r\n".repeat(50).as_bytes(), None), None);
        assert!(cal("DECLINECOUNTER", "", "DTSTART:20261221T100000Z\r\n").is_none());
        assert!(cal("COUNTER", "", "SUMMARY:sem data\r\n").is_none());
        assert!(cal("REQUEST", "", "SUMMARY:sem data\r\n").is_none());
        assert!(cal("REQUEST", "", "DTSTART:20261341T990000Z\r\n").is_none());
        // Sem METHOD: informativo. Com method= no Content-Type, vale ele.
        let body = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:u\nDTSTART:20261221T100000Z\nEND:VEVENT\nEND:VCALENDAR\n";
        assert_eq!(
            parse(body.as_bytes(), None).unwrap().method,
            Method::Publish
        );
        assert_eq!(
            parse(body.as_bytes(), Some("request")).unwrap().method,
            Method::Request
        );
        // Endereço do organizador que tentaria injetar outro destinatário.
        for bad in [
            "mailto:a@x.org,b@y.org",
            "mailto:a@x.org>\tb",
            "http://x.org",
            "mailto:@x",
        ] {
            let e = cal(
                "REQUEST",
                "",
                &format!("DTSTART:20261221T100000Z\r\nORGANIZER:{bad}\r\n"),
            )
            .unwrap();
            assert_eq!(e.organizer, None, "{bad}");
            assert_eq!(e.reply("eu@x.org", None, Partstat::Accepted, 0), None);
        }
        // Título gigante e com truque de direção do texto.
        let e = cal(
            "REQUEST",
            "",
            &format!(
                "DTSTART:20261221T100000Z\r\nSUMMARY:\u{202e}{}\r\n",
                "ç".repeat(5000)
            ),
        )
        .unwrap();
        assert!(e.summary.len() <= MAX_TEXT && !e.summary.contains('\u{202e}'));
        // Regra absurda termina.
        let e = cal(
            "REQUEST",
            "",
            "DTSTART:00010101T000000Z\r\nRRULE:FREQ=DAILY;BYMONTH=2;BYMONTHDAY=31\r\n",
        )
        .unwrap();
        assert!(e.occurrence(ts("20261221T100000Z"), &[]).is_some());
    }

    #[test]
    fn reply_is_minimal_folded_and_parses_back() {
        let e = cal(
            "REQUEST",
            NY,
            &format!(
                "SEQUENCE:3\r\nRECURRENCE-ID;TZID=Eastern Standard Time:20260715T100000\r\n\
                 DTSTART;TZID=Eastern Standard Time:20260715T110000\r\nSUMMARY:{}\r\n\
                 ORGANIZER;CN=Ana:mailto:ana@x.org\r\nATTENDEE:mailto:eu@x.org\r\nATTENDEE:mailto:bia@x.org\r\n",
                "Reunião, ".repeat(15)
            ),
        )
        .unwrap();
        let now = ts("20260701T120000Z");
        let r = e
            .reply(
                "eu@x.org",
                Some("Eu \"Mesmo\"\r\nX:1"),
                Partstat::Tentative,
                now,
            )
            .unwrap();
        assert!(r.ends_with("END:VCALENDAR\r\n"));
        assert!(r.split("\r\n").all(|l| l.len() <= 75), "{r}");
        assert!(r.contains("RECURRENCE-ID:20260715T140000Z\r\n"));
        let back = parse(r.as_bytes(), None).unwrap();
        assert_eq!(
            (back.method, back.uid.as_str(), back.sequence, back.dtstamp),
            (Method::Reply, "u1@x.org", 3, now)
        );
        assert_eq!(back.organizer.unwrap().email, "ana@x.org");
        assert_eq!(
            back.attendees,
            vec![Person {
                name: Some("Eu 'Mesmo' X:1".into()),
                email: "eu@x.org".into(),
                partstat: Some(Partstat::Tentative)
            }]
        );
        assert_eq!(back.summary, e.summary);
    }
}
