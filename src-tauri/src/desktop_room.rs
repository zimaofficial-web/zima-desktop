//! Desktop icons make room for the cards (Windows), the way macOS does it: an icon under a card moves to the first free
//! place from the left edge, and goes back once no card is in its way. Which icons moved, and from where, is noted in
//! Zima's data folder: one the user has moved since stays where it is, and uninstalling puts the others back.
#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub type Spot = (i32, i32);
/// Left, top, right, bottom.
pub type Area = (i32, i32, i32, i32);
pub type Icon = (String, i32, i32);

/// How the desktop lays its icons out: the size of one place, and where the first icon sits in the first one.
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub cell: Spot,
    pub first: Spot,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aside {
    /// Each icon moved for a card: where the user had it, and where it went.
    pub moved: BTreeMap<String, (Spot, Spot)>,
    /// « Auto arrange icons » was on and had to go off: Windows would have put the icons back under the cards.
    pub auto_arrange: bool,
    /// The user turned it on again meanwhile: the icons are left alone.
    pub leave: bool,
}

impl Aside {
    /// Windows puts an icon on its own grid, whose rows can be further apart than it says: each one's real place counts.
    fn landed(&mut self, now: &[Icon]) {
        for (name, x, y) in now {
            if let Some((_, put)) = self.moved.get_mut(name) {
                *put = (*x, *y);
            }
        }
    }
}

fn overlap(a: Area, b: Area) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

impl Grid {
    /// The grid the icons sit on, read from the icons themselves (its start differs between Windows versions and scales).
    pub fn of(icons: &[Icon], cell: Spot, screen: Area) -> Option<Grid> {
        if cell.0 < 16 || cell.1 < 16 {
            return None;
        }
        let mut seen: BTreeMap<Spot, usize> = BTreeMap::new();
        for (_, x, y) in icons.iter().filter(|(_, x, y)| *x >= screen.0 && *x < screen.2 && *y >= screen.1 && *y < screen.3) {
            *seen.entry(((x - screen.0) % cell.0, (y - screen.1) % cell.1)).or_default() += 1;
        }
        let first = seen.into_iter().max_by_key(|(_, n)| *n).map_or((cell.0 / 5, 2), |(spot, _)| spot);
        Some(Grid { cell, first })
    }

    /// The room an icon takes, its name included.
    fn room(&self, at: Spot) -> Area {
        let (x, y) = (at.0 - self.first.0.min(self.cell.0 / 3), at.1 - self.first.1.min(self.cell.1 / 5));
        (x, y, x + self.cell.0, y + self.cell.1)
    }

    /// The same place, give or take Windows' own snapping.
    fn same(&self, a: Spot, b: Spot) -> bool {
        (a.0 - b.0).abs() * 2 < self.cell.0 && (a.1 - b.1).abs() * 2 < self.cell.1
    }

    /// Would the two icons cover each other?
    fn clash(&self, a: Spot, b: Spot) -> bool {
        (a.0 - b.0).abs() * 4 < self.cell.0 * 3 && (a.1 - b.1).abs() * 4 < self.cell.1 * 3
    }

    /// Every place on the screen, column by column from the left edge, like Windows fills a desktop.
    fn places(self, screen: Area) -> impl Iterator<Item = Spot> {
        let columns = (screen.2 - screen.0) / self.cell.0;
        let rows = (screen.3 - screen.1) / self.cell.1;
        (0..columns).flat_map(move |i| (0..rows).map(move |j| (screen.0 + self.first.0 + i * self.cell.0, screen.1 + self.first.1 + j * self.cell.1)))
    }
}

/// Which icons move where, for these cards, and what to note. `busy` is not offered to them either (the dock).
pub fn plan(now: &[Icon], aside: &BTreeMap<String, (Spot, Spot)>, grid: Grid, cards: &[Area], busy: &[Area], screen: Area) -> (Vec<Icon>, BTreeMap<String, (Spot, Spot)>) {
    let under = |at: Spot| cards.iter().any(|c| overlap(grid.room(at), *c));
    let mut taken: Vec<Spot> = Vec::new();
    let (mut back, mut away): (Vec<(&String, Spot, Spot)>, Vec<(&String, Spot, Spot)>) = (Vec::new(), Vec::new());
    let (mut moves, mut noted) = (Vec::new(), BTreeMap::new());
    for (name, x, y) in now {
        let at = (*x, *y);
        // Moved for a card, and still there: it belongs to `first`.
        match aside.get(name).filter(|(_, put)| grid.same(*put, at)).map(|(first, _)| *first) {
            Some(first) if !under(first) => back.push((name, at, first)),
            Some(first) if under(at) => away.push((name, at, first)),
            Some(first) => {
                taken.push(at);
                noted.insert(name.clone(), (first, at));
            }
            None if under(at) => away.push((name, at, at)),
            None => taken.push(at),
        }
    }
    for (name, at, first) in back {
        if !taken.iter().any(|t| grid.clash(*t, first)) {
            taken.push(first);
            moves.push((name.clone(), first.0, first.1));
        } else if under(at) {
            away.push((name, at, first)); // another icon has its place now
        } else {
            taken.push(at);
            noted.insert(name.clone(), (first, at));
        }
    }
    for (name, at, first) in away {
        let free = grid.places(screen).find(|p| {
            let room = grid.room(*p);
            !cards.iter().chain(busy).any(|c| overlap(room, *c)) && !taken.iter().any(|t| grid.clash(*t, *p))
        });
        // A full desktop: it stays where it is.
        let to = free.unwrap_or(at);
        taken.push(to);
        if !grid.same(first, to) {
            noted.insert(name.clone(), (first, to));
        }
        if to != at {
            moves.push((name.clone(), to.0, to.1));
        }
    }
    (moves, noted)
}

/// One pass: the moves, whether Windows may arrange the icons itself from now on, and what to note.
pub fn pass(now: &[Icon], auto: bool, aside: &Aside, grid: Grid, cards: &[Area], busy: &[Area], screen: Area) -> (Vec<Icon>, bool, Aside) {
    if auto && (aside.auto_arrange || aside.leave) && !cards.is_empty() {
        return (Vec::new(), true, Aside { leave: true, ..Aside::default() });
    }
    let (moves, moved) = plan(now, &aside.moved, grid, cards, busy, screen);
    // Off only while an icon is out of its place.
    let off = (auto || aside.auto_arrange) && !moved.is_empty();
    ((!auto || off).then_some(moves).unwrap_or_default(), if off { false } else { auto || aside.auto_arrange }, Aside { moved, auto_arrange: off, leave: false })
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::win32::desktop_icons::{rearrange, settled};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;

    static ONE_AT_A_TIME: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    /// No board (turned off, or Zima is quitting): a last word from its page must not move the icons again.
    static NO_BOARD: AtomicBool = AtomicBool::new(false);

    /// The board is shown.
    pub fn board_shown() {
        NO_BOARD.store(false, Ordering::SeqCst);
    }

    pub fn board_gone() -> bool {
        NO_BOARD.load(Ordering::SeqCst)
    }

    /// No cards any more: every icon goes back.
    pub fn all_back() {
        NO_BOARD.store(true, Ordering::SeqCst);
        make_room(Vec::new(), Vec::new(), crate::desktop_icons::whole_desktop());
    }

    fn file() -> std::path::PathBuf {
        crate::storage::db::data_dir().join("desktop_aside.json")
    }

    fn noted() -> Aside {
        std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Moves the icons for these cards (screen px). No cards: every icon goes back.
    pub(super) fn make_room(cards: Vec<Area>, busy: Vec<Area>, screen: Area) {
        let mine = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
        let _one = ONE_AT_A_TIME.lock();
        // The taskbar going or coming writes every icon's old place back for a few seconds: after that, and once more if
        // it happened during the moves.
        for _ in 0..3 {
            let read = settled();
            if ASKED.load(Ordering::SeqCst) != mine {
                return; // the cards have moved on, and the next in line knows where
            }
            one_pass(cards.clone(), busy.clone(), screen);
            if settled() == read {
                return;
            }
        }
    }

    fn one_pass(cards: Vec<Area>, busy: Vec<Area>, screen: Area) {
        let before = noted();
        if cards.is_empty() && before == Aside::default() {
            return;
        }
        let Some(list) = crate::desktop_icons::desktop_listview() else { return };
        // The icons' places count from the corner of the window that shows them, which spans every screen.
        let mut zero = POINT::default();
        let _ = unsafe { ScreenToClient(list, &mut zero) };
        let local = |a: Area| (a.0 + zero.x, a.1 + zero.y, a.2 + zero.x, a.3 + zero.y);
        let (cards, busy, screen) = (cards.into_iter().map(local).collect::<Vec<_>>(), busy.into_iter().map(local).collect::<Vec<_>>(), local(screen));
        let seen = before.clone();
        let after = rearrange(
            move |now, cell, auto| {
                let grid = Grid::of(now, cell, screen)?;
                Some(pass(now, auto, &seen, grid, &cards, &busy, screen))
            },
            Aside::landed,
        );
        match after {
            Some(after) if after == Aside::default() => {
                let _ = std::fs::remove_file(file());
            }
            Some(after) if after != before => {
                if let Ok(json) = serde_json::to_string(&after) {
                    let _ = std::fs::write(file(), json);
                }
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
pub use win::{all_back, board_shown};

/// The board tells where its cards are, in screen pixels from its own corner, and what the dock covers for good.
#[tauri::command]
pub async fn desk_make_room(window: tauri::WebviewWindow, cards: Vec<[i32; 4]>, busy: Vec<[i32; 4]>) -> Result<(), String> {
    #[cfg(windows)]
    {
        if win::board_gone() {
            return Ok(());
        }
        let at = window.outer_position().map_err(|e| e.to_string())?;
        let size = window.outer_size().map_err(|e| e.to_string())?;
        let on_screen = move |r: Vec<[i32; 4]>| r.into_iter().take(64).map(|[l, t, r, b]| (l + at.x, t + at.y, r + at.x, b + at.y)).collect::<Vec<_>>();
        let screen = (at.x, at.y, at.x + size.width as i32, at.y + size.height as i32);
        tauri::async_runtime::spawn_blocking(move || win::make_room(on_screen(cards), on_screen(busy), screen)).await.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (window, cards, busy);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = (0, 0, 1000, 620);
    const CELL: Spot = (100, 100);

    fn at(name: &str, x: i32, y: i32) -> Icon {
        (name.into(), x, y)
    }
    fn grid(icons: &[Icon]) -> Grid {
        Grid::of(icons, CELL, SCREEN).unwrap()
    }
    /// The desktop after the moves.
    fn done(now: &[Icon], moves: &[Icon]) -> Vec<Icon> {
        now.iter().map(|i| moves.iter().find(|m| m.0 == i.0).unwrap_or(i).clone()).collect()
    }

    #[test]
    fn an_icon_under_a_card_goes_to_the_left_edge_and_back() {
        let home = [at("bin", 20, 2), at("notes", 20, 102), at("report", 720, 302), at("photo", 820, 302)];
        let card = [(690, 280, 960, 420)];
        let (moves, noted) = plan(&home, &BTreeMap::new(), grid(&home), &card, &[], SCREEN);
        assert_eq!(moves, [at("report", 20, 202), at("photo", 20, 302)], "the first free places of the first column");
        let moved = done(&home, &moves);
        // Nothing changes while the card stays.
        assert_eq!(plan(&moved, &noted, grid(&moved), &card, &[], SCREEN), (vec![], noted.clone()));
        // The card is dragged off « report » only.
        let (moves, still) = plan(&moved, &noted, grid(&moved), &[(810, 280, 990, 420)], &[], SCREEN);
        assert_eq!(moves, [at("report", 720, 302)]);
        assert_eq!(still.keys().collect::<Vec<_>>(), ["photo"]);
        // No card any more: everything is where the user had it, and nothing is left noted.
        let (moves, left) = plan(&moved, &noted, grid(&moved), &[], &[], SCREEN);
        assert_eq!(done(&moved, &moves), home);
        assert!(left.is_empty());
    }

    #[test]
    fn rows_further_apart_than_windows_says_still_lead_back() {
        // 160 px between two rows, where Windows says 100: the last place asked for lands on the row above.
        let home = [at("a", 20, 2), at("b", 20, 162), at("c", 20, 322), at("d", 520, 322)];
        let card = [(500, 300, 700, 400)];
        let (moves, noted) = plan(&home, &BTreeMap::new(), grid(&home), &card, &[], SCREEN);
        assert_eq!(moves.len(), 1);
        let mut aside = Aside { moved: noted, ..Aside::default() };
        let mut moved = home.to_vec();
        moved[3] = at("d", 20, 482);
        aside.landed(&moved);
        assert_eq!(aside.moved["d"], ((520, 322), (20, 482)));
        let (moves, left) = plan(&moved, &aside.moved, grid(&moved), &[], &[], SCREEN);
        assert_eq!((moves, left), (vec![at("d", 520, 322)], BTreeMap::new()));
    }

    #[test]
    fn an_icon_the_user_moved_meanwhile_stays_there() {
        let home = [at("a", 20, 2), at("b", 520, 202)];
        let card = [(500, 200, 700, 300)];
        let (moves, noted) = plan(&home, &BTreeMap::new(), grid(&home), &card, &[], SCREEN);
        let mut moved = done(&home, &moves);
        moved[1] = at("b", 320, 402);
        assert_eq!(plan(&moved, &noted, grid(&moved), &[], &[], SCREEN), (vec![], BTreeMap::new()));
    }

    #[test]
    fn places_under_cards_the_dock_and_other_icons_are_not_offered() {
        let home = [at("a", 120, 2), at("b", 520, 202)];
        let cards = [(500, 200, 700, 300), (0, 0, 100, 250)];
        let dock = [(0, 500, 1000, 620)];
        let (moves, _) = plan(&home, &BTreeMap::new(), grid(&home), &cards, &dock, SCREEN);
        assert_eq!(moves, [at("b", 20, 302)]);
        // One column under a dock on the left edge, and « a » in the next.
        let (moves, _) = plan(&home, &BTreeMap::new(), grid(&home), &cards[..1], &[(0, 0, 80, 620)], SCREEN);
        assert_eq!(moves, [at("b", 120, 102)]);
    }

    #[test]
    fn a_taken_place_and_a_full_desktop_lose_no_icon() {
        // « b » went aside; the user then put « c » where it was.
        let noted = BTreeMap::from([("b".to_string(), ((520, 202), (20, 102)))]);
        let now = [at("a", 20, 2), at("b", 20, 102), at("c", 520, 202)];
        let (moves, still) = plan(&now, &noted, grid(&now), &[], &[], SCREEN);
        assert!(moves.is_empty(), "it doesn't cover the other one");
        assert_eq!(still, noted);
        // Every place in use.
        let full: Vec<Icon> = (0..10).flat_map(|i| (0..6).map(move |j| at(&format!("{i}-{j}"), 20 + i * 100, 2 + j * 100))).collect();
        assert_eq!(plan(&full, &BTreeMap::new(), grid(&full), &[(500, 200, 590, 290)], &[], SCREEN), (vec![], BTreeMap::new()));
    }

    #[test]
    fn auto_arrange_goes_off_only_while_an_icon_is_aside() {
        let home = [at("a", 20, 2), at("b", 20, 102)];
        let g = grid(&home);
        let clear = [(600, 0, 900, 300)];
        assert_eq!(pass(&home, true, &Aside::default(), g, &clear, &[], SCREEN), (vec![], true, Aside::default()), "no icon in the way: left on");
        let over = [(0, 0, 90, 90)];
        let (moves, auto, aside) = pass(&home, true, &Aside::default(), g, &over, &[], SCREEN);
        assert_eq!((moves.len(), auto, aside.auto_arrange), (1, false, true));
        let moved = done(&home, &moves);
        let (moves, auto, aside) = pass(&moved, false, &aside, g, &[], &[], SCREEN);
        assert_eq!((done(&moved, &moves), auto, aside), (home.to_vec(), true, Aside::default()), "back, and on again");
    }

    #[test]
    fn auto_arrange_turned_on_again_by_the_user_is_respected() {
        let now = [at("a", 20, 2)];
        let over = [(0, 0, 90, 90)];
        let was = Aside { auto_arrange: true, moved: BTreeMap::from([("a".to_string(), ((20, 2), (20, 102)))]), leave: false };
        let (moves, auto, aside) = pass(&now, true, &was, grid(&now), &over, &[], SCREEN);
        assert_eq!((moves.len(), auto, aside.leave), (0, true, true));
        let (moves, auto, aside) = pass(&now, true, &aside, grid(&now), &over, &[], SCREEN);
        assert_eq!((moves.len(), auto, aside.leave), (0, true, true), "also at the next look");
        // Off again, by the user: the icons make room as usual.
        assert_eq!(pass(&now, false, &aside, grid(&now), &over, &[], SCREEN).0.len(), 1);
    }

    #[test]
    fn a_scattered_desktop_and_a_second_screen_on_the_left_work_too() {
        // The main screen starts at 1920 in the icons' own coordinates; one icon sits on the other screen.
        let main: Area = (1920, 0, 2920, 620);
        let now = [at("other", 300, 300), at("a", 1933, 7), at("b", 2500, 250), at("c", 2033, 7)];
        let g = Grid::of(&now, CELL, main).unwrap();
        assert_eq!(g.first, (13, 7));
        let (moves, _) = plan(&now, &BTreeMap::new(), g, &[(2450, 200, 2700, 400)], &[], main);
        assert_eq!(moves, [at("b", 1933, 107)]);
    }
}
