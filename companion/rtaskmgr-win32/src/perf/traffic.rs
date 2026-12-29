use super::*;
use std::time::Instant;
use windows_sys::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};

#[derive(Default)]
pub(super) struct Traffic {
    previous: HashMap<u64, (u64, u64)>,
    last: Option<Instant>,
}

fn rates(old: Option<(u64, u64)>, now: (u64, u64), seconds: f64) -> (f64, f64) {
    let Some((rx, tx)) = old.filter(|_| seconds > 0.) else { return (0., 0.) };
    (now.0.saturating_sub(rx) as f64 / seconds, now.1.saturating_sub(tx) as f64 / seconds)
}

impl Traffic {
    pub(super) fn read(&mut self) -> Option<Vec<NetIf>> {
        let mut ptr = null_mut();
        unsafe {
            if GetIfTable2(&mut ptr) != 0 || ptr.is_null() {
                return None;
            }
            let now = Instant::now();
            let dt = self.last.replace(now).map_or(0., |t| now.duration_since(t).as_secs_f64());
            let mut next = HashMap::new();
            let mut list = vec![];
            for row in
                std::slice::from_raw_parts(std::ptr::addr_of!((*ptr).Table).cast::<MIB_IF_ROW2>(), (*ptr).NumEntries as usize)
            {
                if row.OperStatus != IfOperStatusUp || row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                    continue;
                }
                let key = row.InterfaceLuid.Value;
                let value = (row.InOctets, row.OutOctets);
                let (rx, tx) = rates(self.previous.get(&key).copied(), value, dt);
                next.insert(key, value);
                let name = String::from_utf16_lossy(&row.Alias).trim_end_matches('\0').to_owned();
                let speed = row.ReceiveLinkSpeed;
                list.push(NetIf { name, rx, tx, bw: if speed == u64::MAX { 0. } else { speed as f64 } });
            }
            FreeMibTable(ptr.cast());
            self.previous = next;
            Some(list)
        }
    }
}

#[test]
fn counters_handle_warmup_resets_and_fractional_intervals() {
    assert_eq!(rates(None, (500, 100), 1.), (0., 0.));
    assert_eq!(rates(Some((100, 200)), (612, 456), 0.5), (1024., 512.));
    assert_eq!(rates(Some((900, 200)), (612, 456), 2.), (0., 128.));
    assert_eq!(rates(Some((1, 2)), (2, 3), 0.), (0., 0.));
}
