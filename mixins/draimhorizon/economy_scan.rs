// A scanner may click navigation only, never an item, buy/sell button or bid.
use claim_borders_relay_client::translation::Language;
use std::collections::{BTreeSet, VecDeque};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Market,
    Auction,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub slot: usize,
    pub item: String,
    /// The stack size the server shows (a lot's amount on the new auction pages).
    pub count: u32,
    pub name: String,
    pub lore: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct Page {
    pub family: Kind,
    pub fingerprint: u64,
    pub buttons: Vec<Button>,
    /// "Auction House · 2/5" in the window title: this page and the page count.
    pub position: Option<(u32, u32)>,
    /// The balance printed in the title, without its unit.
    pub balance: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Category,
    Goods,
    Listing,
    Preview,
    Back,
    Previous,
    Next,
    Close,
    Balance,
    News,
    Help,
    Mine,
    Mail,
    ClaimAll,
    Claim,
    Buy(u32),
    Sell(u32),
    SellAll,
    Chart(u8),
    Bid,
    Inspect,
}
impl Role {
    pub fn service(self) -> bool {
        !matches!(
            self,
            Self::Category
                | Self::Goods
                | Self::Listing
                | Self::Preview
                | Self::Claim
                | Self::Inspect
        )
    }
    pub fn transaction(self) -> bool {
        matches!(
            self,
            Self::Buy(_) | Self::Sell(_) | Self::SellAll | Self::Bid | Self::Claim | Self::ClaimAll
        )
    }
    pub fn navigation(self) -> bool {
        matches!(
            self,
            Self::Category
                | Self::Goods
                | Self::Back
                | Self::Previous
                | Self::Next
                | Self::Close
                | Self::Mine
                | Self::Mail
                | Self::Chart(_)
        )
    }
}
pub fn listing_text(b: &Button) -> Option<String> {
    // Encoded stacks carry the server's listing facts in their final lore lines.
    // A custom item name must not override those facts.
    if let Some(at) = b.lore.iter().rposition(|l| l.starts_with('#')) {
        let first = &b.lore[at];
        if first.split('·').count() == 4 {
            return Some(first.clone());
        }
        if let Some(lines) = b.lore.get(at..at + 4) {
            let text = lines.join(" · ");
            if text.len() <= 4096 {
                return Some(text);
            }
        }
    }
    if b.name.starts_with('#') && b.name.split('·').count() == 4 {
        Some(b.name.clone())
    } else {
        review_listing_text(b)
    }
}
/// Lot numbers the mod makes up for lots whose page does not show one; never sent to the server.
pub const SYNTHETIC_LOT: u64 = 1 << 62;
pub fn synthetic_lot(id: u64) -> bool {
    id >= SYNTHETIC_LOT
}
/// The current auction pages show each lot as lore ("Buy Now · 50 coins", "Seller · Alex",
/// "Ends in 1d 2h") without its number; only its review page names it ("Listing #787 · 16 ×
/// Iron Ingot"). Both become the classic "#id count title · price · seller · time left" text,
/// a browse lot with a made-up number tied to its slot and terms.
fn review_listing_text(b: &Button) -> Option<String> {
    let line = |prefix: &str| b.lore.iter().find_map(|l| l.strip_prefix(prefix));
    let price = line("Buy Now · ")?;
    let seller = line("Seller · ")?;
    let ends = line("Ends in ")?;
    let (id, count, title) = if let Some(rest) = b.name.strip_prefix("Listing #") {
        let (id, rest) = rest.split_once(" · ")?;
        let (count, title) = rest.split_once(" × ")?;
        (
            id.parse::<u64>().ok()?,
            count.parse::<u32>().ok()?,
            title.to_owned(),
        )
    } else {
        let title = if b.name.trim().is_empty() {
            item_title(&b.item)
        } else {
            b.name.clone()
        };
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for part in [
            &b.slot.to_string(),
            &b.item,
            &b.count.to_string(),
            price,
            seller,
        ] {
            for byte in part.bytes().chain([0]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        (SYNTHETIC_LOT | (hash % SYNTHETIC_LOT), b.count, title)
    };
    let text = format!("#{id} {count} {title} · {price} · {seller} · {ends} left");
    (id > 0 && count > 0 && !title.contains('·') && text.len() <= 4096).then_some(text)
}
/// "minecraft:iron_ingot" → "Iron Ingot", for stacks without a display name.
fn item_title(item: &str) -> String {
    item.rsplit(':')
        .next()
        .unwrap_or(item)
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
/// What a server window's title says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    pub family: Kind,
    pub position: Option<(u32, u32)>,
    /// The balance the auction prints at the title's end ("… 1,250c"), without its unit.
    pub balance: Option<String>,
}
pub fn title(raw: &str) -> Option<Title> {
    let raw = raw.trim();
    let lower = raw.to_lowercase();
    let family = |family| {
        Some(Title {
            family,
            position: None,
            balance: None,
        })
    };
    match lower.as_str() {
        // /shop opens the same menu as /market.
        "market" | "shop" | "рынок" | "маркет" | "магазин" => {
            return family(Kind::Market);
        }
        "auction house" | "аукцион" | "аукционный дом" => {
            return family(Kind::Auction);
        }
        _ => {}
    }
    // The auction pads its title to put the balance at the right edge.
    let (head, balance) = match raw.rsplit_once("  ") {
        Some((head, tail)) => {
            let value = tail.trim().strip_suffix('c')?;
            super::claim_borders_economy::money(value)?;
            (head.trim_end(), Some(value.to_owned()))
        }
        None => (raw, None),
    };
    let position = if let Some(rest) = head.strip_prefix("Auction House · ") {
        let (page, pages) = rest.split_once('/')?;
        let (page, pages) = (page.parse::<u32>().ok()?, pages.parse::<u32>().ok()?);
        if !(1..=pages).contains(&page) {
            return None;
        }
        Some((page, pages))
    } else if head == "Auction House"
        || head
            .strip_prefix("Review Listing #")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
    {
        None
    } else {
        return None;
    };
    Some(Title {
        family: Kind::Auction,
        position,
        balance,
    })
}
/// One step towards a lot the catalogue saw on auction page `target`: its own slot once it is
/// on the open page, otherwise the page arrow towards that page. None when neither applies
/// (the lot left its page, or the window is not a numbered auction page).
pub fn seek_step(page: &Page, lot: u64, target: u32) -> Option<usize> {
    if page.family != Kind::Auction {
        return None;
    }
    if let Some(b) = page
        .buttons
        .iter()
        .find(|b| b.slot < 45 && role(page, b) == Role::Listing && listing_number(b) == Some(lot))
    {
        return Some(b.slot);
    }
    let (current, _) = page.position?;
    let towards = match target.cmp(&current) {
        std::cmp::Ordering::Greater => Role::Next,
        std::cmp::Ordering::Less => Role::Previous,
        std::cmp::Ordering::Equal => return None,
    };
    page.buttons
        .iter()
        .find(|b| role(page, b) == towards)
        .map(|b| b.slot)
}
/// The auction's filters show every lot: all listing types, all categories.
pub fn unfiltered(page: &Page) -> bool {
    let shows = |slot: usize, item: &str, choice: &str| {
        page.buttons
            .iter()
            .any(|b| b.slot == slot && b.item == item && b.lore.iter().any(|l| l.trim() == choice))
    };
    shows(1, "minecraft:bell", "▶ All Listings") && shows(2, "minecraft:hopper", "▶ All categories")
}
/// A page arrow of either layout: an arrow named "Next page", or a spectral arrow named
/// "Next page · 3" on the current auction.
fn page_arrow(b: &Button, slot: usize, names: [&str; 2]) -> bool {
    b.slot == slot
        && matches!(
            b.item.as_str(),
            "minecraft:arrow" | "minecraft:spectral_arrow"
        )
        && names.iter().any(|n| {
            b.name == *n
                || b.name
                    .strip_prefix(n)
                    .and_then(|rest| rest.strip_prefix(" · "))
                    .is_some_and(|page| page.parse::<u32>().is_ok())
        })
}
pub fn market_detail(page: &Page) -> bool {
    page.family == Kind::Market
        && page.buttons.iter().any(|b| {
            [39, 41].contains(&b.slot)
                && matches!(b.item.as_str(), "minecraft:map" | "minecraft:filled_map")
                && b.name.starts_with("Price chart")
        })
}
pub fn role(page: &Page, b: &Button) -> Role {
    use Role::*;
    let name = b.name.as_str();
    if b.slot == 53 && b.item == "minecraft:barrier" && matches!(name, "Close" | "Закрыть") {
        return Close;
    }
    if b.slot == 48
        && b.item == "minecraft:gold_ingot"
        && (name.starts_with("Balance:") || name.starts_with("Баланс:"))
    {
        return Balance;
    }
    if b.item == "minecraft:arrow" && b.slot == 45 && matches!(name, "Back" | "Назад") {
        return Back;
    }
    if page_arrow(b, 47, ["Previous page", "Предыдущая страница"]) {
        return Previous;
    }
    if page_arrow(b, 51, ["Next page", "Следующая страница"]) {
        return Next;
    }
    match page.family {
        Kind::Market => {
            if b.slot == 46
                && b.item == "minecraft:paper"
                && (name.contains("Movers over 24") || name.contains("Динамика"))
            {
                return News;
            }
            if market_detail(page) {
                if b.slot == 13 {
                    return Preview;
                }
                for (slot, n) in [(19, 1), (20, 16), (21, 64)] {
                    if b.slot == slot
                        && b.item == "minecraft:lime_concrete"
                        && name.starts_with(&format!("Buy {n} for "))
                    {
                        return Buy(n);
                    }
                }
                for (slot, n) in [(23, 1), (24, 16), (25, 64)] {
                    if b.slot == slot
                        && b.item == "minecraft:red_concrete"
                        && name.starts_with(&format!("Sell {n} for "))
                    {
                        return Sell(n);
                    }
                }
                if b.slot == 31 && b.item == "minecraft:hopper" && name.starts_with("Sell all ") {
                    return SellAll;
                }
                if [39, 41].contains(&b.slot)
                    && matches!(b.item.as_str(), "minecraft:map" | "minecraft:filled_map")
                    && name.starts_with("Price chart")
                {
                    return Chart(if b.slot == 39 { 1 } else { 7 });
                }
            }
            if b.slot < 45
                && b.lore.iter().any(|l| {
                    l.strip_suffix(" items")
                        .is_some_and(|n| n.parse::<u32>().is_ok())
                })
            {
                return Category;
            }
            if b.slot < 45
                && b.lore
                    .iter()
                    .any(|l| l.starts_with("Price: ") || l.starts_with("Цена: "))
            {
                return Goods;
            }
        }
        Kind::Auction => {
            if b.slot == 24 && b.item == "minecraft:red_stained_glass_pane" && name == "Back" {
                return Back;
            }
            // The current layout: filters on top, services along the bottom row.
            match (b.slot, b.item.as_str(), name) {
                (1, "minecraft:bell", "Type")
                | (2, "minecraft:hopper", "Category")
                | (6, "minecraft:comparator", "Sort") => return Category,
                (4, "minecraft:book", "Auction House") => return Help,
                (50, "minecraft:player_head", "My Trades") => return Mine,
                // Its left click claims the mailbox at once.
                (52, "minecraft:chest", "Claim Items") => return ClaimAll,
                (40, "minecraft:lime_concrete" | "minecraft:gray_concrete", _)
                    if name.starts_with("Buy for ") =>
                {
                    return Buy(0);
                }
                _ => {}
            }
            if b.slot == 46 && b.item == "minecraft:chest" && name.starts_with("Your listings") {
                return Mine;
            }
            if b.slot == 50 && b.item == "minecraft:barrel" && name.starts_with("Your mail") {
                return Mail;
            }
            if b.slot == 49 && b.item == "minecraft:book" {
                return Help;
            }
            if b.slot == 49 && b.item == "minecraft:hopper" && name == "Claim everything" {
                return ClaimAll;
            }
            if b.slot == 20 && b.item == "minecraft:lime_concrete" {
                if name.starts_with("Buy ") {
                    return Buy(0);
                }
                if name.starts_with("Bid ") {
                    return Bid;
                }
            }
            if listing_text(b).is_some() {
                return if b.slot == 22
                    && (b.name.starts_with("Listing #")
                        || page
                            .buttons
                            .iter()
                            .any(|b| b.slot == 20 && b.item == "minecraft:lime_concrete"))
                {
                    Preview
                } else {
                    Listing
                };
            }
            if b.slot < 45
                && (name.starts_with("Claim ") || b.lore.iter().any(|l| l.starts_with("Claim ")))
            {
                return Claim;
            }
            if b.slot < 45 && name.ends_with(" listings)") {
                return Category;
            }
        }
    }
    Inspect
}
// A confirmation expires, and cannot be replayed after a page, slot or price update.
pub fn confirmed_button(
    page: &Page,
    window: &str,
    expected_window: &str,
    button: &Button,
    prepared_at: u64,
    now: u64,
) -> bool {
    now >= prepared_at
        && now - prepared_at <= 10_000
        && window == expected_window
        && page.buttons.iter().any(|b| b == button)
}
#[derive(Clone, Debug)]
pub enum Step {
    Wait,
    Click(usize),
    Finished,
    Stopped(Stop),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    OtherMenu,
    TimeLimit,
    PageNotChanged,
    PageLimit,
    CategoriesChanged,
}
impl Stop {
    pub fn label_in(self, language: Language) -> &'static str {
        match self {
            Self::OtherMenu => language.text("Открыто другое меню", "Another menu opened"),
            Self::TimeLimit => language.text(
                "Сканирование ограничено 10 минутами",
                "Scan limited to 10 minutes",
            ),
            Self::PageNotChanged => language.text(
                "Сервер не переключил страницу",
                "Server did not change the page",
            ),
            Self::PageLimit => language.text("Достигнут предел страниц", "Page limit reached"),
            Self::CategoriesChanged => {
                language.text("Список категорий изменился", "Category list changed")
            }
        }
    }
}
/// How long the server's window may be missing before the catalogue session is over. The engine
/// leaves the container screen only on an explicit ContainerClose, and a server swapping one
/// window for the next sends the close and the open back to back; this only has to outlast the
/// gap between two network polls, and a longer absence is a real close. A wrong value costs
/// convenience, not data: ending the session never prunes the saved lots.
pub const WINDOW_GRACE_MS: u64 = 1500;
/// How long the server's window has been missing: the one owner of the grace rule, shared by
/// the catalogue walk and the catalogue session.
#[derive(Default)]
pub struct Absence(Option<u64>);
impl Absence {
    /// Called every frame with whether the window is missing. True once it has been missing
    /// for longer than the grace period.
    pub fn gone(&mut self, away: bool, now: u64) -> bool {
        if !away {
            self.0 = None;
            return false;
        }
        now.saturating_sub(*self.0.get_or_insert(now)) > WINDOW_GRACE_MS
    }
}
/// One opening of the auction catalogue. Every new opening walks the auction again, however
/// recently the last walk finished; frames of one opening, a walk already under way and a
/// window swapped for a moment never start a second walk.
#[derive(Default)]
pub struct Session {
    shown: bool,
    away: Absence,
}
impl Session {
    pub fn shown(&self) -> bool {
        self.shown
    }
    /// Called every frame with whether the server's window is open. True when the session ended.
    pub fn window(&mut self, open: bool, now: u64) -> bool {
        if self.away.gone(!open, now) && self.shown {
            self.shown = false;
            return true;
        }
        false
    }
    /// The auction's home page is on screen: whether a walk should start now.
    pub fn home(&mut self, walking: bool, refresh: bool) -> bool {
        let opening = !std::mem::replace(&mut self.shown, true);
        !walking && (opening || refresh)
    }
    /// The catalogue stepped aside for a server page (My listings, Mail).
    pub fn leave(&mut self) {
        self.shown = false;
    }
}
#[derive(Default)]
pub struct Scanner {
    pub active: bool,
    pub kind: Option<Kind>,
    pub pages: u32,
    /// The walk reached the end of the whole auction; limits, timeouts and stops leave it false.
    pub complete: bool,
    /// Lots the server counted on the home page ("All listings (264 listings)").
    expected: Option<u32>,
    /// Lot numbers seen on the pages of this walk.
    lots: BTreeSet<u64>,
    listing_pages: u32,
    last_listing: u64,
    /// A page with nothing left to click, waiting to be seen unchanged once more.
    candidate: Option<Vec<Button>>,
    blank_since: Option<u64>,
    categories: VecDeque<(usize, String)>,
    home_seen: bool,
    in_category: bool,
    waiting: Option<(u64, u64)>,
    last: u64,
    started: u64,
}
impl Scanner {
    pub fn start(&mut self, kind: Kind, now: u64) {
        *self = Self {
            active: true,
            kind: Some(kind),
            started: now,
            ..Self::default()
        };
    }
    pub fn stop(&mut self) {
        self.active = false;
        self.waiting = None;
    }
    pub fn next(&mut self, page: &Page, now: u64, delay: u64, limit: u32) -> Step {
        if !self.active {
            return Step::Wait;
        }
        if self.kind != Some(page.family) {
            self.stop();
            return Step::Stopped(Stop::OtherMenu);
        }
        if now.saturating_sub(self.started) > 600000 {
            self.stop();
            return Step::Stopped(Stop::TimeLimit);
        }
        if let Some((old, at)) = self.waiting {
            if old == page.fingerprint {
                if now.saturating_sub(at) > 8000 {
                    self.stop();
                    return Step::Stopped(Stop::PageNotChanged);
                }
                return Step::Wait;
            }
            self.waiting = None;
        }
        if now.saturating_sub(self.last) < delay {
            return Step::Wait;
        }
        if self.pages >= limit {
            self.stop();
            return Step::Stopped(Stop::PageLimit);
        }
        if page.family == Kind::Auction {
            // OpenScreen installs an empty window and the slots follow in later packets, so a
            // blank page is a window not filled yet, never the end of the auction.
            if page.buttons.is_empty() {
                let since = *self.blank_since.get_or_insert(now);
                if now.saturating_sub(since) > 8000 {
                    self.stop();
                    return Step::Stopped(Stop::PageNotChanged);
                }
                return Step::Wait;
            }
            self.blank_since = None;
            for b in page.buttons.iter().filter(|b| b.slot < 45) {
                if role(page, b) == Role::Listing
                    && let Some(id) = listing_number(b)
                    && self.lots.len() < 20_000
                {
                    self.lots.insert(id);
                }
            }
            if page.buttons.iter().any(|b| role(page, b) == Role::Listing)
                && self.last_listing != page.fingerprint
            {
                self.last_listing = page.fingerprint;
                self.listing_pages += 1;
            }
        }
        let arrow = |slot: usize, name: &str| {
            page.buttons.iter().any(|b| match name {
                "Back" => {
                    b.slot == slot && b.item == "minecraft:arrow" && role(page, b) == Role::Back
                }
                _ => page_arrow(b, slot, [name, "Следующая страница"]),
            })
        };
        let click = match page.family {
            Kind::Auction => {
                if let Some(b) = page.buttons.iter().find(|b| {
                    b.slot == 10
                        && b.item == "minecraft:nether_star"
                        && (b.name.starts_with("All listings (")
                            || b.name.starts_with("Все лоты ("))
                }) {
                    if self.expected.is_none() {
                        self.expected = Some(count_in(&b.name).unwrap_or(u32::MAX));
                    }
                    // The server's own count of zero is the evidence of an empty auction.
                    (self.expected != Some(0)).then_some(b.slot)
                } else if arrow(51, "Next page") {
                    Some(51)
                } else {
                    None
                }
            }
            Kind::Market => {
                let home = !arrow(45, "Back")
                    && page.buttons.iter().any(|b| {
                        b.slot < 45
                            && b.lore.iter().any(|s| {
                                s.strip_suffix(" items")
                                    .or_else(|| s.strip_suffix(" предметов"))
                                    .is_some_and(|n| n.parse::<u32>().is_ok())
                            })
                    });
                if home {
                    if !self.home_seen {
                        self.home_seen = true;
                        self.categories.extend(
                            page.buttons
                                .iter()
                                .filter(|b| {
                                    b.slot < 45
                                        && b.lore.iter().any(|s| {
                                            s.strip_suffix(" items")
                                                .is_some_and(|n| n.parse::<u32>().is_ok())
                                        })
                                })
                                .map(|b| (b.slot, b.name.clone())),
                        );
                    }
                    if self.in_category {
                        self.categories.pop_front();
                        self.in_category = false;
                    }
                    match self.categories.front() {
                        Some((slot, name))
                            if page
                                .buttons
                                .iter()
                                .any(|b| b.slot == *slot && b.name == *name) =>
                        {
                            self.in_category = true;
                            Some(*slot)
                        }
                        Some(_) => {
                            self.stop();
                            return Step::Stopped(Stop::CategoriesChanged);
                        }
                        None => None,
                    }
                } else if arrow(51, "Next page") {
                    Some(51)
                } else if self.home_seen && arrow(45, "Back") {
                    Some(45)
                } else {
                    None
                }
            }
        };
        if let Some(slot) = click {
            self.candidate = None;
            self.pages += 1;
            self.last = now;
            self.waiting = Some((page.fingerprint, now));
            Step::Click(slot)
        } else {
            // Packets of one page change can reach the client across two polls, so a page
            // with nothing to click counts as the end only when it is seen unchanged on a
            // later frame too.
            if page.family == Kind::Auction && self.candidate.as_ref() != Some(&page.buttons) {
                self.candidate = Some(page.buttons.clone());
                return Step::Wait;
            }
            self.pages += 1;
            self.complete = self.reached_the_end(page);
            self.stop();
            Step::Finished
        }
    }
    /// Whether the last page seen proves every lot was walked. The server's count on the home
    /// page and the lots actually seen must agree, the last page must be a listing page with
    /// its previous-page button (a page not filled in yet has neither), and a walk that
    /// cannot show this stays partial: the saved lots are kept, nothing is pruned.
    fn reached_the_end(&self, page: &Page) -> bool {
        if page.family != Kind::Auction {
            return false;
        }
        match self.expected {
            Some(0) => self.lots.is_empty(),
            Some(n) if n != u32::MAX => {
                self.pages >= 2
                    // A little slack on big auctions: the count may include lots the pager never shows.
                    && self.lots.len() + n as usize / 50 >= n as usize
                    && page.buttons.iter().any(|b| role(page, b) == Role::Listing)
                    && (self.listing_pages < 2
                        || page.buttons.iter().any(|b| role(page, b) == Role::Previous))
            }
            // The current layout counts pages in the title instead of lots on a home page:
            // the walk saw every page of the unfiltered auction, or the auction is empty.
            _ => {
                unfiltered(page)
                    && match page.position {
                        Some((last, pages)) => {
                            last == pages
                                && self.listing_pages >= pages
                                && !page.buttons.iter().any(|b| role(page, b) == Role::Next)
                        }
                        None => {
                            self.lots.is_empty()
                                && page
                                    .buttons
                                    .iter()
                                    .any(|b| b.slot == 22 && b.name == "No matching listings")
                        }
                    }
            }
        }
    }
}
/// The lot number of a listing button ("#1165 64 Netherrack · …").
fn listing_number(b: &Button) -> Option<u64> {
    listing_text(b)?
        .strip_prefix('#')?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}
/// The number inside the first parenthesis of "All listings (264 listings)".
fn count_in(name: &str) -> Option<u32> {
    let rest = name.split_once(" (")?.1;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = rest[digits.len()..].chars().next();
    (!digits.is_empty() && matches!(after, Some(' ' | ')')))
        .then(|| digits.parse().ok())
        .flatten()
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A button of the current auction, as captured from play.playhorizon.dev.
    fn live(slot: usize, item: &str, count: u32, name: &str, lore: &[&str]) -> Button {
        Button {
            slot,
            item: format!("minecraft:{item}"),
            count,
            name: name.into(),
            lore: lore.iter().map(|l| (*l).into()).collect(),
        }
    }
    fn live_page(page: u32, pages: u32, lots: &[(usize, &str, u32, &str, &str)]) -> Page {
        let mut buttons = vec![
            live(
                1,
                "bell",
                1,
                "Type",
                &["▶ All Listings", "  Buy Now", "  Auctions"],
            ),
            live(
                2,
                "hopper",
                1,
                "Category",
                &["▶ All categories", "  Copper"],
            ),
            live(
                4,
                "book",
                1,
                "Auction House",
                &["Sale fee · 3%", "/ah help · commands"],
            ),
            live(6, "comparator", 1, "Sort", &["▶ Cheapest", "  Newest"]),
            live(46, "spyglass", 1, "Search", &["Left-click: search in chat"]),
            live(
                49,
                "writable_book",
                1,
                "Create Listing",
                &["Left-click: choose an item"],
            ),
            live(
                50,
                "player_head",
                1,
                "My Trades",
                &["Left-click: My Listings (0)"],
            ),
            live(52, "chest", 1, "Claim Items", &["Left-click: claim now"]),
            live(53, "barrier", 1, "Close", &[]),
        ];
        if page > 1 {
            buttons.push(live(
                47,
                "spectral_arrow",
                1,
                &format!("Previous page · {}", page - 1),
                &[],
            ));
        }
        if page < pages {
            buttons.push(live(
                51,
                "spectral_arrow",
                1,
                &format!("Next page · {}", page + 1),
                &[],
            ));
        }
        for (slot, item, count, price, seller) in lots {
            buttons.push(live(
                *slot,
                item,
                *count,
                "",
                &[
                    &format!("Buy Now · {price}"),
                    &format!("Seller · {seller}"),
                    "Ends in 1d 19h",
                    "Left-click: review listing",
                ],
            ));
        }
        Page {
            family: Kind::Auction,
            fingerprint: 1000 + u64::from(page),
            buttons,
            position: Some((page, pages)),
            balance: Some("0".into()),
        }
    }
    #[test]
    fn current_auction_titles_carry_page_and_balance() {
        let t = title("Auction House · 1/5            0c").unwrap();
        assert_eq!(
            (t.family, t.position, t.balance.as_deref()),
            (Kind::Auction, Some((1, 5)), Some("0"))
        );
        let t = title("Auction House · 12/40   1,250.5c").unwrap();
        assert_eq!(
            (t.position, t.balance.as_deref()),
            (Some((12, 40)), Some("1,250.5"))
        );
        let t = title("Auction House                   0c").unwrap();
        assert_eq!((t.family, t.position), (Kind::Auction, None));
        assert_eq!(
            title("Review Listing #787             0c").unwrap().family,
            Kind::Auction
        );
        assert_eq!(title("Auction House").unwrap().family, Kind::Auction);
        assert_eq!(title("Shop").unwrap().family, Kind::Market);
        for other in [
            "My Auctions                      0c",
            "Auction House · 6/5   0c",
            "Auction House · 1/5   lots",
            "Review Listing #78x   0c",
            "Chest",
        ] {
            assert_eq!(title(other), None, "{other}");
        }
    }
    #[test]
    fn current_auction_lots_read_without_a_number_and_reviews_with_one() {
        let page = live_page(1, 5, &[(40, "iron_ingot", 16, "1,500 coins", "nal3xon")]);
        let lot = page.buttons.iter().find(|b| b.slot == 40).unwrap();
        let text = listing_text(lot).unwrap();
        let id = listing_number(lot).unwrap();
        assert!(synthetic_lot(id));
        assert_eq!(
            text,
            format!("#{id} 16 Iron Ingot · 1,500 coins · nal3xon · 1d 19h left")
        );
        assert_eq!(role(&page, lot), Role::Listing);
        let parsed = super::super::claim_borders_economy::listing(&text, &lot.item, 0, 0).unwrap();
        assert_eq!(
            (parsed.id, parsed.count, parsed.cost, parsed.seller.as_str()),
            (id, 16, 150_000, "nal3xon")
        );
        // The same lot keeps its number; another slot or price is another lot.
        assert_eq!(listing_number(&lot.clone()), Some(id));
        let mut moved = lot.clone();
        moved.slot = 41;
        assert_ne!(listing_number(&moved), Some(id));
        let review = Page {
            family: Kind::Auction,
            fingerprint: 9,
            buttons: vec![
                live(4, "iron_ingot", 16, "", &[]),
                live(
                    22,
                    "book",
                    1,
                    "Listing #787 · 16 × Iron Ingot",
                    &[
                        "Buy Now · 1,500 coins",
                        "Average · 93.75c each",
                        "Seller · nal3xon",
                        "Ends in 1d 18h",
                    ],
                ),
                live(
                    40,
                    "gray_concrete",
                    1,
                    "Buy for 1,500 coins",
                    &["You need more coins to buy this.", "Left-click: buy now"],
                ),
                live(45, "arrow", 1, "Back", &["Return to Auction House"]),
                live(53, "barrier", 1, "Close", &[]),
            ],
            position: None,
            balance: Some("0".into()),
        };
        let roles: Vec<_> = review.buttons.iter().map(|b| role(&review, b)).collect();
        assert_eq!(
            roles,
            [
                Role::Inspect,
                Role::Preview,
                Role::Buy(0),
                Role::Back,
                Role::Close
            ]
        );
        assert_eq!(
            listing_text(&review.buttons[1]).unwrap(),
            "#787 16 Iron Ingot · 1,500 coins · nal3xon · 1d 18h left"
        );
        assert!(Role::Buy(0).transaction());
    }
    #[test]
    fn current_auction_controls_keep_services_and_claims_out_of_navigation() {
        let page = live_page(2, 5, &[]);
        let by_slot = |slot| role(&page, page.buttons.iter().find(|b| b.slot == slot).unwrap());
        assert_eq!(by_slot(47), Role::Previous);
        assert_eq!(by_slot(51), Role::Next);
        assert_eq!(by_slot(53), Role::Close);
        assert_eq!(by_slot(50), Role::Mine);
        assert_eq!(by_slot(4), Role::Help);
        for slot in [1, 2, 6] {
            assert_eq!(by_slot(slot), Role::Category);
        }
        // "Claim Items" claims the mailbox on a left click: never a page to walk into.
        assert_eq!(by_slot(52), Role::ClaimAll);
        assert!(!by_slot(52).navigation());
        assert!(!by_slot(46).navigation() && !by_slot(49).navigation());
        assert!(unfiltered(&page));
    }
    #[test]
    fn current_auction_walk_follows_next_page_and_proves_the_end_by_page_count() {
        let pages = [
            live_page(1, 3, &[(9, "dirt", 64, "5 coins", "Alex")]),
            live_page(2, 3, &[(9, "stone", 64, "6 coins", "Alex")]),
            live_page(3, 3, &[(9, "cake", 1, "30 coins", "Bob")]),
        ];
        let mut s = walk();
        assert!(matches!(run(&mut s, &pages[..1]), Step::Click(51)));
        assert!(matches!(run(&mut s, &pages[1..2]), Step::Click(51)));
        assert!(matches!(run(&mut s, &pages[2..]), Step::Finished));
        assert!(s.complete);
        assert_eq!(s.lots.len(), 3);
        // A filtered walk or one that skipped pages may not prune saved lots.
        let mut filtered = pages.clone();
        for p in &mut filtered {
            p.buttons[0].lore[0] = "  All Listings".into();
        }
        let mut s = walk();
        run(&mut s, &filtered);
        assert!(!s.complete);
        let mut s = walk();
        assert!(matches!(run(&mut s, &pages[2..]), Step::Finished));
        assert!(!s.complete);
        // An empty, unfiltered auction says so in place of lots.
        let mut empty = live_page(1, 1, &[]);
        empty.position = None;
        empty.buttons.push(live(
            22,
            "paper",
            1,
            "No matching listings",
            &["Left-click: reset filters"],
        ));
        let mut s = walk();
        assert!(matches!(run(&mut s, &[empty]), Step::Finished));
        assert!(s.complete);
    }
    #[test]
    fn a_numberless_lot_is_found_by_walking_to_its_page_and_never_bought() {
        let lots = [(9, "dirt", 64, "5 coins", "Alex")];
        let page3 = live_page(3, 5, &lots);
        let id = listing_number(page3.buttons.iter().find(|b| b.slot == 9).unwrap()).unwrap();
        assert_eq!(seek_step(&live_page(1, 5, &[]), id, 3), Some(51));
        assert_eq!(seek_step(&live_page(5, 5, &[]), id, 3), Some(47));
        assert_eq!(seek_step(&page3, id, 3), Some(9));
        // Its page no longer holds it (sold or moved): stop instead of wandering.
        assert_eq!(seek_step(&live_page(3, 5, &[]), id, 3), None);
        // The step is a page arrow or the lot itself, which only opens its review page.
        for page in [live_page(1, 5, &lots), page3.clone()] {
            if let Some(slot) = seek_step(&page, id, 3) {
                let b = page.buttons.iter().find(|b| b.slot == slot).unwrap();
                assert!(matches!(
                    role(&page, b),
                    Role::Next | Role::Previous | Role::Listing
                ));
            }
        }
    }
    #[test]
    fn english_stop_reasons_have_no_russian_text() {
        for stop in [
            Stop::OtherMenu,
            Stop::TimeLimit,
            Stop::PageNotChanged,
            Stop::PageLimit,
            Stop::CategoriesChanged,
        ] {
            let text = stop.label_in(Language::English);
            assert!(!text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)));
        }
    }
    #[test]
    fn menu_roles_keep_services_out_of_goods_and_preserve_trade_quantities() {
        let mut p = Page {
            family: Kind::Market,
            fingerprint: 1,
            buttons: vec![Button {
                slot: 39,
                item: "minecraft:map".into(),
                count: 1,
                name: "Price chart, 24 hours".into(),
                lore: vec![],
            }],
            position: None,
            balance: None,
        };
        let b = |slot, item: &str, name: &str| Button {
            slot,
            item: item.into(),
            count: 1,
            name: name.into(),
            lore: vec![],
        };
        assert_eq!(
            role(&p, &b(48, "minecraft:gold_ingot", "Balance: 3,935 coins")),
            Role::Balance
        );
        assert_eq!(
            role(&p, &b(20, "minecraft:lime_concrete", "Buy 16 for 33 coins")),
            Role::Buy(16)
        );
        assert_eq!(
            role(&p, &b(24, "minecraft:red_concrete", "Sell 16 for 32 coins")),
            Role::Sell(16)
        );
        assert_eq!(
            role(&p, &b(31, "minecraft:hopper", "Sell all your Wheat")),
            Role::SellAll
        );
        assert_eq!(
            role(&p, &b(19, "minecraft:stone", "Buy 1 for 2")),
            Role::Inspect
        );
        p.family = Kind::Auction;
        assert_eq!(
            role(&p, &b(24, "minecraft:red_stained_glass_pane", "Back")),
            Role::Back
        );
        assert_eq!(
            role(&p, &b(49, "minecraft:hopper", "Claim everything")),
            Role::ClaimAll
        );
        assert!(!Role::ClaimAll.navigation());
        assert!(Role::ClaimAll.transaction());
        let custom = Button {
            slot: 0,
            item: "minecraft:netherrack".into(),
            count: 1,
            name: "Незерак".into(),
            lore: vec![
                "#1165 64 Netherrack".into(),
                "1 coins (0.02 each)".into(),
                "rdblclient".into(),
                "1d 22h left".into(),
            ],
        };
        assert_eq!(
            listing_text(&custom).unwrap(),
            "#1165 64 Netherrack · 1 coins (0.02 each) · rdblclient · 1d 22h left"
        );
        assert_eq!(role(&p, &custom), Role::Listing);
        let mut unnamed = custom.clone();
        unnamed.name.clear();
        assert_eq!(role(&p, &unnamed), Role::Listing);
        assert_eq!(listing_text(&unnamed), listing_text(&custom));
        let mut forged = custom.clone();
        forged.name = "#9 1 Dirt · 99 coins (99 each) · Wrong · 1d left".into();
        assert_eq!(listing_text(&forged), listing_text(&custom));
        let legacy = Button {
            name: listing_text(&custom).unwrap(),
            lore: Vec::new(),
            ..custom.clone()
        };
        assert_eq!(listing_text(&legacy), listing_text(&custom));
        assert_eq!(
            role(&p, &b(11, "minecraft:chest", "Other (91 listings)")),
            Role::Category
        );
    }
    #[test]
    fn confirmation_expires_and_rejects_changed_prices_and_windows() {
        let button = Button {
            slot: 20,
            item: "minecraft:lime_concrete".into(),
            count: 1,
            name: "Buy 16 for 50 coins".into(),
            lore: vec!["Exact server total".into()],
        };
        let mut page = Page {
            family: Kind::Market,
            fingerprint: 1,
            buttons: vec![button.clone()],
            position: None,
            balance: None,
        };
        assert!(confirmed_button(
            &page, "window-a", "window-a", &button, 100, 101
        ));
        assert!(!confirmed_button(
            &page, "window-b", "window-a", &button, 100, 101
        ));
        assert!(!confirmed_button(
            &page, "window-a", "window-a", &button, 100, 10101
        ));
        page.buttons[0].name = "Buy 16 for 60 coins".into();
        assert!(!confirmed_button(
            &page, "window-a", "window-a", &button, 100, 101
        ));
        page.buttons[0] = button.clone();
        page.buttons[0].lore.push("Limit changed".into());
        assert!(!confirmed_button(
            &page, "window-a", "window-a", &button, 100, 101
        ));
    }
    #[test]
    fn auction_scanner_never_clicks_buy_or_confirm_controls() {
        let mut s = Scanner::default();
        s.start(Kind::Auction, 0);
        let p = Page {
            family: Kind::Auction,
            fingerprint: 1,
            buttons: vec![Button {
                slot: 20,
                item: "minecraft:lime_concrete".into(),
                count: 1,
                name: "Buy 64 for 100 coins".into(),
                lore: vec![],
            }],
            position: None,
            balance: None,
        };
        // A page with nothing to click ends the walk only once seen unchanged again.
        assert!(matches!(s.next(&p, 1000, 500, 20), Step::Wait));
        assert!(matches!(s.next(&p, 1300, 500, 20), Step::Finished));
    }
    #[test]
    fn navigation_waits_for_a_different_page_and_times_out() {
        let mut s = Scanner::default();
        s.start(Kind::Auction, 0);
        let p = Page {
            family: Kind::Auction,
            fingerprint: 1,
            buttons: vec![Button {
                slot: 51,
                item: "minecraft:arrow".into(),
                count: 1,
                name: "Next page".into(),
                lore: vec![],
            }],
            position: None,
            balance: None,
        };
        assert!(matches!(s.next(&p, 1000, 500, 20), Step::Click(51)));
        assert!(matches!(s.next(&p, 2000, 500, 20), Step::Wait));
        assert!(matches!(s.next(&p, 10001, 500, 20), Step::Stopped(_)));
    }
    fn lot(slot: usize, id: u64) -> Button {
        Button {
            slot,
            item: "minecraft:diamond".into(),
            count: 1,
            name: String::new(),
            lore: vec![
                format!("#{id} 4 Diamond"),
                "40 coins (10.00 each)".into(),
                "Alex_1".into(),
                "1d 2h left".into(),
            ],
        }
    }
    fn arrow(slot: usize, name: &str) -> Button {
        Button {
            slot,
            item: "minecraft:arrow".into(),
            count: 1,
            name: name.into(),
            lore: vec![],
        }
    }
    fn home(count: &str) -> Page {
        Page {
            family: Kind::Auction,
            fingerprint: 1,
            buttons: vec![Button {
                slot: 10,
                item: "minecraft:nether_star".into(),
                count: 1,
                name: format!("All listings ({count})"),
                lore: vec![],
            }],
            position: None,
            balance: None,
        }
    }
    /// A listing page: lots from `first`, a previous arrow after page one, a next arrow unless last.
    fn listing_page(first: u64, lots: u64, previous: bool, next: bool) -> Page {
        let mut buttons: Vec<_> = (0..lots).map(|i| lot(i as usize, first + i)).collect();
        if previous {
            buttons.push(arrow(47, "Previous page"));
        }
        if next {
            buttons.push(arrow(51, "Next page"));
        }
        Page {
            family: Kind::Auction,
            fingerprint: 100 + first,
            buttons,
            position: None,
            balance: None,
        }
    }
    fn blank() -> Page {
        Page {
            family: Kind::Auction,
            fingerprint: 7,
            buttons: vec![],
            position: None,
            balance: None,
        }
    }
    /// Feeds pages the way the client does, a later frame each time; returns the last step.
    fn run(s: &mut Scanner, pages: &[Page]) -> Step {
        let mut now = 1000;
        let mut step = Step::Wait;
        for page in pages {
            for _ in 0..4 {
                now += 1000;
                step = s.next(page, now, 0, 50);
                if !matches!(step, Step::Wait) {
                    break;
                }
            }
        }
        step
    }
    fn walk() -> Scanner {
        let mut s = Scanner::default();
        s.start(Kind::Auction, 0);
        s
    }
    #[test]
    fn shared_absence_timer_handles_zero_boundaries_and_reopening() {
        let mut absence = Absence::default();
        assert!(!absence.gone(true, 0));
        assert!(!absence.gone(true, WINDOW_GRACE_MS));
        assert!(absence.gone(true, WINDOW_GRACE_MS + 1));
        assert!(!absence.gone(false, 2000));
        assert!(!absence.gone(true, 3000));
        assert!(!absence.gone(true, 3000 + WINDOW_GRACE_MS));
        assert!(absence.gone(true, 3001 + WINDOW_GRACE_MS));
    }
    #[test]
    fn completion_count_slack_is_bounded_and_still_requires_a_terminal_listing_page() {
        let mut s = walk();
        s.expected = Some(100);
        s.pages = 3;
        s.listing_pages = 2;
        s.lots.extend(1..=98);
        let last = listing_page(98, 1, true, false);
        assert!(s.reached_the_end(&last));
        assert!(!s.reached_the_end(&blank()));
        assert!(!s.reached_the_end(&listing_page(98, 1, false, false)));
        s.lots.remove(&98);
        assert!(!s.reached_the_end(&last));
        s.expected = Some(u32::MAX);
        assert!(!s.reached_the_end(&last));
    }
    #[test]
    fn a_walk_to_a_settled_last_page_with_every_counted_lot_is_complete() {
        let mut s = walk();
        let step = run(
            &mut s,
            &[
                home("5 listings"),
                listing_page(1, 3, false, true),
                listing_page(4, 2, true, false),
            ],
        );
        assert!(matches!(step, Step::Finished));
        assert!(s.complete);
    }
    #[test]
    fn one_page_auction_is_complete_by_count_alone() {
        let mut s = walk();
        let step = run(
            &mut s,
            &[home("2 listings"), listing_page(1, 2, false, false)],
        );
        assert!(matches!(step, Step::Finished));
        assert!(s.complete);
    }
    #[test]
    fn a_blank_page_is_never_the_end_of_the_auction() {
        // Right after the server opens the window its slots are still empty.
        let mut s = walk();
        let step = run(
            &mut s,
            &[home("5 listings"), listing_page(1, 3, false, true), blank()],
        );
        assert!(matches!(step, Step::Wait));
        assert!(!s.complete && s.active);
        // It never fills in: the walk stops, not complete.
        assert!(matches!(
            s.next(&blank(), 20_000, 0, 50),
            Step::Stopped(Stop::PageNotChanged)
        ));
        assert!(!s.complete);
    }
    #[test]
    fn a_page_that_fills_in_between_frames_is_walked_on() {
        let mut s = walk();
        let step = run(
            &mut s,
            &[home("5 listings"), listing_page(1, 3, false, true)],
        );
        assert!(matches!(step, Step::Click(51)));
        // Next page arrives without its arrow first (packets split across polls) ...
        let partial = listing_page(4, 2, false, false);
        assert!(matches!(s.next(&partial, 9000, 0, 50), Step::Wait));
        // ... and complete on the next frame: still a candidate, not the end.
        let whole = listing_page(4, 2, true, false);
        assert!(matches!(s.next(&whole, 10_000, 0, 50), Step::Wait));
        assert!(matches!(s.next(&whole, 11_000, 0, 50), Step::Finished));
        assert!(s.complete);
    }
    #[test]
    fn a_partial_tail_page_without_the_previous_button_is_not_complete() {
        // Stable for two frames, lacks the previous-page button and half its lots.
        let mut s = walk();
        let step = run(
            &mut s,
            &[
                home("5 listings"),
                listing_page(1, 3, false, true),
                listing_page(4, 1, false, false),
            ],
        );
        assert!(matches!(step, Step::Finished));
        assert!(!s.complete, "{:?}", s.lots);
    }
    #[test]
    fn a_walk_that_saw_fewer_lots_than_the_server_counted_is_not_complete() {
        let mut s = walk();
        let step = run(
            &mut s,
            &[
                home("9 listings"),
                listing_page(1, 3, false, true),
                listing_page(4, 2, true, false),
            ],
        );
        assert!(matches!(step, Step::Finished));
        assert!(!s.complete);
    }
    #[test]
    fn a_home_page_without_a_readable_count_proves_nothing() {
        let mut s = walk();
        let step = run(&mut s, &[home("many"), listing_page(1, 2, false, false)]);
        assert!(matches!(step, Step::Finished));
        assert!(!s.complete);
    }
    #[test]
    fn an_empty_auction_is_complete_only_on_the_servers_zero_count() {
        let mut s = walk();
        assert!(matches!(run(&mut s, &[home("0 listings")]), Step::Finished));
        assert!(s.complete);
        // A blank or half-loaded home page is not that evidence.
        let mut t = walk();
        let step = run(&mut t, &[blank()]);
        assert!(matches!(step, Step::Wait));
        assert!(!t.complete);
        // Zero counted but lots on the page: the count was stale, keep the data.
        let mut u = walk();
        run(&mut u, &[home("0 listings")]);
        let mut v = walk();
        v.expected = Some(0);
        v.lots.insert(5);
        assert!(!v.reached_the_end(&home("0 listings")));
    }
    #[test]
    fn limits_timeouts_and_stops_are_not_complete() {
        let mut limited = walk();
        assert!(matches!(
            limited.next(&home("5 listings"), 1000, 0, 1),
            Step::Click(10)
        ));
        assert!(matches!(
            limited.next(&listing_page(1, 3, false, true), 2000, 0, 1),
            Step::Stopped(Stop::PageLimit)
        ));
        assert!(!limited.complete);
        let mut slow = walk();
        assert!(matches!(
            slow.next(&listing_page(1, 3, false, true), 700_000, 0, 50),
            Step::Stopped(Stop::TimeLimit)
        ));
        assert!(!slow.complete);
        // Closing or disconnecting stops the scanner from outside.
        let mut interrupted = walk();
        run(
            &mut interrupted,
            &[home("5 listings"), listing_page(1, 3, false, true)],
        );
        interrupted.stop();
        assert!(!interrupted.complete);
        let mut restarted = Scanner {
            complete: true,
            ..Scanner::default()
        };
        restarted.start(Kind::Auction, 0);
        assert!(!restarted.complete);
    }
    #[test]
    fn count_is_read_from_the_server_label_only() {
        assert_eq!(count_in("All listings (264 listings)"), Some(264));
        assert_eq!(count_in("Все лоты (12 лотов)"), Some(12));
        assert_eq!(count_in("All listings (0 listings)"), Some(0));
        assert_eq!(count_in("All listings (many)"), None);
        assert_eq!(count_in("All listings"), None);
    }
    #[test]
    fn every_new_opening_walks_again_even_right_after_a_finished_walk() {
        let mut session = Session::default();
        // First opening: the home page starts one walk, further frames of it do not.
        assert!(session.home(false, false));
        assert!(!session.home(true, false));
        assert!(
            !session.home(false, false),
            "the same opening never starts twice"
        );
        // The window closes and stays closed: the session is over.
        assert!(!session.window(false, 10_000));
        assert!(session.window(false, 10_000 + WINDOW_GRACE_MS + 1));
        // Reopened three seconds after the walk finished: a fresh walk.
        assert!(!session.window(true, 13_000));
        assert!(session.home(false, false));
    }
    #[test]
    fn a_walk_in_progress_blocks_a_new_opening_from_starting_a_second_one() {
        let mut session = Session::default();
        assert!(session.home(false, false));
        session.window(false, 1);
        assert!(session.window(false, 5000));
        assert!(
            !session.home(true, false),
            "the first walk is still running"
        );
        assert!(
            !session.home(false, false),
            "and the opening is already taken"
        );
    }
    #[test]
    fn a_window_swapped_for_a_moment_keeps_the_session() {
        let mut session = Session::default();
        assert!(session.home(false, false));
        assert!(!session.window(false, 5000));
        assert!(!session.window(false, 5000 + WINDOW_GRACE_MS));
        assert!(!session.window(true, 5000 + WINDOW_GRACE_MS + 1));
        assert!(!session.home(false, false), "same session: no second walk");
    }
    #[test]
    fn refresh_walks_again_inside_a_session_and_leaving_ends_it() {
        let mut session = Session::default();
        assert!(session.home(false, false));
        assert!(session.home(false, true));
        assert!(!session.home(true, true), "never while one is running");
        session.leave();
        assert!(!session.shown());
        assert!(session.home(false, false));
    }
}
