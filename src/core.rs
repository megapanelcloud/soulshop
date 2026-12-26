//! The state every callback shares, and how it is saved.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::{Ctx, Error, Owner, Result, Subscription, Uuid, raw, scheduler};

use crate::catalog::{self, Catalog};
use crate::commands;
use crate::config::{self, Problems};
use crate::logic::language::Readers;
use crate::logic::market::{Market, Rules, Side, Ticket};
use crate::menus::Session;
use crate::storage::{self, Sources};

/// The most of the log that is kept while it cannot be written, in bytes.
const MAX_UNWRITTEN: usize = 1024 * 1024;

/// Ticks until a change of the ledger or the log is on disk.
const SAVE_DELAY: u64 = 20 * 30;

/// The state of the plugin. No lock is held while the server is called, but for the gate and
/// `disk`, which no callback of a world waits for.
pub struct Core {
    pub dir: PathBuf,
    /// The kind of `soulshop:transaction`.
    pub event: u32,
    catalog: RwLock<Arc<Catalog>>,
    market: Mutex<Market>,
    /// The players with a shop open.
    sessions: Mutex<HashMap<u128, Session>>,
    /// Whether the menu handlers are armed. Its lock is only held to arm and rest them.
    gate: Mutex<bool>,
    handlers: OnceLock<Vec<Subscription>>,
    /// One reload, edit or save at a time. `true` once the plugin stops: nothing is written
    /// any more, as the next one reads the files by then.
    disk: Mutex<bool>,
    save_due: AtomicBool,
    log: Mutex<String>,
    /// Why this server cannot have a shop.
    shut: OnceLock<String>,
    /// The language of the players online.
    pub readers: Arc<Readers>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere left the value whole: every change under these locks is one step.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the ledger answered to a trade.
pub enum Taken {
    /// How many, the factor of the price and how to undo it.
    Some(u32, f64, Ticket),
    Nothing,
    /// The shop was reloaded meanwhile.
    Reloaded,
}

impl Core {
    pub fn new(dir: PathBuf, event: u32) -> Core {
        let readers = Arc::new(Readers::default());
        Core {
            dir,
            event,
            catalog: RwLock::new(Arc::new(Catalog::empty(Arc::clone(&readers)))),
            readers,
            market: Mutex::default(),
            sessions: Mutex::default(),
            gate: Mutex::new(true),
            handlers: OnceLock::new(),
            disk: Mutex::default(),
            save_due: AtomicBool::new(false),
            log: Mutex::default(),
            shut: OnceLock::new(),
        }
    }

    /// Reads the ledger and the shops; what is wrong with the files.
    pub fn start(&self) -> Result<Problems> {
        if let Some(text) = storage::read_ledger(&self.dir) {
            let bad = lock(&self.market).load(&text);
            if bad > 0 {
                storage::set_ledger_aside(&self.dir);
                soulshale_plugin::warn!(
                    "market.tsv: {bad} lines cannot be read; a copy is market.tsv.bad"
                );
            }
        }
        self.reload(|| Ok(()))
    }

    /// Empties the shop for good.
    pub fn shut(&self, why: String) {
        let _disk = lock(&self.disk);
        let _ = self.shut.set(why);
        let mut empty = Catalog::empty(Arc::clone(&self.readers));
        empty.generation = self.catalog().generation.wrapping_add(1);
        let mut catalog = self.catalog.write().unwrap_or_else(PoisonError::into_inner);
        let old = std::mem::replace(&mut *catalog, Arc::new(empty));
        drop(catalog);
        drop(old);
    }

    pub fn catalog(&self) -> Arc<Catalog> {
        let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&catalog)
    }

    // ---- sessions ---------------------------------------------------------------------------

    pub fn session(&self, player: Uuid) -> Option<Session> {
        lock(&self.sessions).get(&player.to_u128()).cloned()
    }

    pub fn set_session(&self, player: Uuid, session: Session) {
        let old = lock(&self.sessions).insert(player.to_u128(), session);
        // It may hold the last of an old catalog, whose stacks go back without a lock held.
        drop(old);
    }

    /// Changes the open session, if there is one.
    pub fn with_session<T>(&self, player: Uuid, f: impl FnOnce(&mut Session) -> T) -> Option<T> {
        lock(&self.sessions).get_mut(&player.to_u128()).map(f)
    }

    /// Ends the session of the menu `container`; `None` when another menu is open by now.
    pub fn end_session(&self, player: Uuid, container: u32) -> Option<Session> {
        let mut sessions = lock(&self.sessions);
        let session = sessions.get(&player.to_u128())?;
        if session.container != container {
            return None;
        }
        let ended = sessions.remove(&player.to_u128());
        if sessions.is_empty() {
            // A busy evening's table is not kept all night.
            sessions.shrink_to(16);
        }
        ended
    }

    pub fn viewers(&self) -> Vec<Uuid> {
        let sessions = lock(&self.sessions);
        sessions.keys().map(|&k| Uuid::from_u128(k)).collect()
    }

    // ---- the gate ---------------------------------------------------------------------------

    pub fn set_handlers(&self, handlers: Vec<Subscription>) {
        let _ = self.handlers.set(handlers);
    }

    /// Arms the menu handlers while a shop is open and rests them otherwise, so the server
    /// builds no menu events for this plugin while nobody shops.
    ///
    /// The gate stays locked while the handlers change, and the sessions are counted under it:
    /// whoever comes last sees every session, so none is open with its handlers resting.
    pub fn update_gate(&self) {
        let mut armed = lock(&self.gate);
        let wanted = !lock(&self.sessions).is_empty();
        if *armed == wanted {
            return;
        }
        for handler in self.handlers.get().into_iter().flatten() {
            if let Err(e) = raw::events::set_armed(handler.0, wanted) {
                soulshale_plugin::error!("a menu handler cannot be switched: {e}");
            }
        }
        *armed = wanted;
    }

    // ---- the ledger -------------------------------------------------------------------------

    /// Reads the ledger; `None` when it is numbered for another catalog.
    pub fn ledger<T>(&self, catalog: &Catalog, f: impl FnOnce(&Market) -> T) -> Option<T> {
        let market = lock(&self.market);
        (market.generation() == catalog.generation).then(|| f(&market))
    }

    pub fn take(
        self: &Arc<Self>,
        catalog: &Catalog,
        player: Uuid,
        (number, rules): (u32, &Rules),
        side: Side,
        n: u32,
    ) -> Taken {
        let mut market = lock(&self.market);
        if market.generation() != catalog.generation {
            return Taken::Reloaded;
        }
        let taken = market.take(number, player.to_u128(), rules, side, n, now());
        drop(market);
        match taken {
            Some((n, factor, ticket)) => {
                self.save_later();
                Taken::Some(n, factor, ticket)
            }
            None => Taken::Nothing,
        }
    }

    /// Forgets the counts of `<section>.<path>`.
    pub fn forget(&self, key: &str) {
        lock(&self.market).forget(key);
    }

    pub fn put_back(&self, catalog: &Catalog, ticket: Ticket) {
        let mut market = lock(&self.market);
        if market.generation() == catalog.generation {
            market.put_back(ticket);
        }
    }

    // ---- disk -------------------------------------------------------------------------------

    /// Adds a line to `transactions.log`.
    pub fn log(self: &Arc<Self>, line: &str) {
        let mut log = lock(&self.log);
        log.push_str(line);
        log.push('\n');
        drop(log);
        self.save_later();
    }

    /// Saves once, half a minute from now, however much changes until then.
    fn save_later(self: &Arc<Self>) {
        if self.save_due.swap(true, Ordering::AcqRel) {
            return;
        }
        let core = Arc::clone(self);
        let task = scheduler::run_on(Owner::Background, SAVE_DELAY, move |_| {
            core.save();
            Ok(())
        });
        if let Err(e) = task {
            self.save_due.store(false, Ordering::Release);
            soulshale_plugin::error!("the shop's stock cannot be saved later: {e}");
        }
    }

    /// Writes what changed. On a background thread, or while the server stops.
    pub fn save(&self) {
        self.save_due.store(false, Ordering::Release);
        let disk = lock(&self.disk);
        if *disk {
            return;
        }
        let catalog = self.catalog();
        let ledger = {
            let mut market = lock(&self.market);
            let same = market.generation() == catalog.generation;
            let restock = |i| if same { catalog.ledger_restock(i) } else { 0 };
            market.save(restock, now())
        };
        let mut failed = Vec::new();
        if let Some(text) = ledger
            && let Err(e) = storage::write(&self.dir.join(storage::LEDGER), &text)
        {
            lock(&self.market).touch();
            failed.push(format!("market.tsv: {e}"));
        }
        let log = std::mem::take(&mut *lock(&self.log));
        if !log.is_empty()
            && let Err(e) = storage::append(&self.dir.join("transactions.log"), &log)
        {
            failed.push(format!("transactions.log: {e}"));
            // Written with the next save, unless the disk has been failing for long.
            let mut newer = lock(&self.log);
            if log.len() + newer.len() <= MAX_UNWRITTEN {
                newer.insert_str(0, &log);
            }
        }
        drop(disk);
        for e in failed {
            soulshale_plugin::error!("cannot write {e}");
        }
    }

    /// Saves for the last time. A change that is under way is finished first, later ones are
    /// refused.
    pub fn close(&self) {
        self.save();
        *lock(&self.disk) = true;
    }

    /// The lock under which files are changed and the shop is replaced; none once the plugin
    /// stops or when this server cannot have a shop.
    pub fn files(&self) -> Result<MutexGuard<'_, bool>> {
        let disk = lock(&self.disk);
        if *disk {
            return Err(Error::msg("the plugin is stopping"));
        }
        match self.shut.get() {
            Some(why) => Err(Error::msg(why.clone())),
            None => Ok(disk),
        }
    }

    /// Reads all files again and swaps the shop; what is wrong with them. On a background
    /// thread. `edit` changes files first; when it fails nothing is reloaded.
    pub fn reload(&self, edit: impl FnOnce() -> Result<()>) -> Result<Problems> {
        let _files = self.files()?;
        edit()?;
        let mut problems = Vec::new();
        let sources = self.sources(&mut problems)?;
        let new = self.build(&sources, &mut problems)?;
        self.swap(new);
        Ok(problems)
    }

    /// The texts of all files.
    pub fn sources(&self, problems: &mut Problems) -> Result<Sources> {
        storage::read(&self.dir, problems)
            .map_err(|e| Error::msg(format!("sections/ cannot be read: {e}")))
    }

    /// The shop these files make, not yet used.
    pub fn build(&self, sources: &Sources, problems: &mut Problems) -> Result<Catalog> {
        // The shop stays as it is rather than trade in another currency than the file means.
        if let Some(why) = config::unusable(&sources.config) {
            return Err(Error::msg(why));
        }
        let mut new = catalog::build(sources, problems)?;
        new.generation = self.catalog().generation.wrapping_add(1);
        new.read_by(Arc::clone(&self.readers));
        let kept = config::superseded(&sources.config);
        if kept > 0 {
            soulshale_plugin::info!(
                "config.toml still has {kept} values written by 0.1.x; their new defaults are used"
            );
        }
        Ok(new)
    }

    /// Puts a built shop to use. Only under [`Core::files`].
    pub fn swap(&self, new: Catalog) {
        register_nodes(&new);
        let new = Arc::new(new);
        let mut market = lock(&self.market);
        market.renumber(new.ledger_keys(), new.generation);
        let mut catalog = self.catalog.write().unwrap_or_else(PoisonError::into_inner);
        let old = std::mem::replace(&mut *catalog, new);
        drop(catalog);
        drop(market);
        // Its stacks go back to the server without a lock held.
        drop(old);
    }
}

/// Tells the server who has the permissions of the sections, groups and items by default.
/// Only nodes of this plugin: registering one would replace another plugin's default.
pub fn register_nodes(catalog: &Catalog) {
    use soulshale_plugin::abi::commands::permission_default;
    let (open, special) = catalog.nodes();
    let open = open.iter().map(|n| (n, permission_default::TRUE));
    let special = special.iter().map(|n| (n, permission_default::FALSE));
    for (node, default) in open
        .chain(special)
        .filter(|(n, _)| commands::is_own_node(n))
    {
        if let Err(e) = raw::commands::register_permission(node, default) {
            soulshale_plugin::warn!("the permission {node} cannot be registered: {e}");
        }
    }
}

/// Runs `f` where the player is, at the next safe point.
pub fn on_player(
    player: Uuid,
    f: impl FnOnce(&Ctx<'_>) -> Result<()> + Send + 'static,
) -> Result<()> {
    scheduler::run_on(Owner::of_entity(player), 0, f).map(drop)
}
