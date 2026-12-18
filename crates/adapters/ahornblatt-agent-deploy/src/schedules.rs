//! What the schedules of a harness (ADR-0148) need besides the harness's own validation.

use ahornblatt_spec::Harness;

/// The time zones a schedule may name.
pub fn time_zones() -> Vec<String> {
    jiff_tzdb::available().map(str::to_owned).collect()
}

/// Whether every `time_zone` of the schedules exists in the IANA database, spelled as Kubernetes
/// reads it (with case). The harness checks only the form (the domain takes no time zone data).
pub fn check_time_zones(harness: &Harness) -> Result<(), String> {
    for (index, schedule) in harness.schedules.iter().enumerate() {
        let Some(zone) = schedule.time_zone.as_deref() else {
            continue;
        };
        if !jiff_tzdb::get(zone).is_some_and(|(canonical, _)| canonical == zone) {
            return Err(format!(
                "/schedules/{index}/time_zone: '{zone}' is not a time zone: write an IANA name \
                 such as Europe/Berlin or UTC, or leave it out for the cluster's own"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ahornblatt_spec::Harness;

    use super::*;

    fn harness(zone: &str) -> Harness {
        Harness::parse(&format!(
            r#"{{ "version": 1, "name": "bot", "spec": "bot.json", "schedules": [
                {{ "name": "a", "cron": "@daily", "input": "x" }},
                {{ "name": "b", "cron": "@daily", "input": "x", "time_zone": "{zone}" }} ] }}"#
        ))
        .unwrap()
    }

    #[test]
    fn a_time_zone_that_does_not_exist_is_refused_with_its_place() {
        for good in ["Europe/Berlin", "UTC", "Etc/UTC", "America/Argentina/Salta"] {
            assert_eq!(check_time_zones(&harness(good)), Ok(()), "{good}");
        }
        for bad in ["Europe/Berln", "europe/berlin", "CEST"] {
            assert_eq!(
                check_time_zones(&harness(bad)),
                Err(format!(
                    "/schedules/1/time_zone: '{bad}' is not a time zone: write an IANA name such as \
                     Europe/Berlin or UTC, or leave it out for the cluster's own"
                ))
            );
        }
    }
}
