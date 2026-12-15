// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Bank deposits through the title's own transaction system.
//!
//! Writing the bank item's quantity by hand — what this file did up to
//! 3.3.0 — only changes what the title shows: while the shown number
//! and the account's real state differ, the title refuses every bank
//! transaction (BuckMe purchases, the ATM, family savings) until a
//! reload puts the real one back. The deposit here is instead filed
//! the way the title itself pays money in: a new transaction, the slot
//! search told the bank's currency definition, one change per slot,
//! then the commit. Money deposited this way is real — it can be
//! spent, withdrawn and transferred, and the HUD and phone follow on
//! their own, through the title's own bookkeeping.
//!
//! The sequence and its constants are ported from ACDevkit/Kerosene
//! `src/wallet.cpp` (MIT), 0.12.0 — itself merged from realKarasu's
//! pull request #98 and Storm's #125, on worldsmith's transaction
//! method (GPL-3.0-or-later) — with the entity resolution recorded by
//! KillianG's mod SDK and letilav0/VISE (both MIT). All target the
//! title's 1.0.2.1 build, and so does this file.
//!
//! The important points are:
//!
//! - nothing is called unless the image size matches and the first
//!   bytes of every title function used are exactly what Kerosene
//!   recorded;
//! - the deposit writes nothing to the title's memory: the transaction
//!   record, the slot list and the change records are this module's
//!   own stack memory, handed to the title by pointer — every write
//!   into the account is the title's own;
//! - the balance never goes down: lowering it by hand is what corrupts
//!   the account, so a smaller target is refused (Kerosene's stance —
//!   the title lowers BuckMe through a spend or a transfer);
//! - the commit is quick, but the booking lands on the title's own
//!   time: confirmation is the bank getter rising, watched over the
//!   next frames — never a sleep on the title's thread.

use super::mem;

const IMAGE_SIZE: u32 = 0x0B06_D000;

/// The title functions the deposit uses, build 1.0.2.1.
const READY_RVA: usize = 0x0012_9270; // u32 (u32 id, u64 storage): the inventory is usable
const CURRENCY_DEF_RVA: usize = 0x0333_8D40; // void* (u32 currency hash)
/// The local player's physical entity information: the global holds a
/// pointer, whose +0x9C is the ped handle the entity lookup wants.
const INFO_RVA: usize = 0x0AB5_6E38;
const ENTITY_FROM_HANDLE_RVA: usize = 0x050A_B0D0; // entity* (u32 handle)
const HANDLE_OFF: usize = 0x9C;
/// The title's own bank balance getter, no argument: what it says is
/// what the title counts, so the deposit's math and its confirmation
/// are done in its terms.
const BANK_GETTER_RVA: usize = 0x00B7_C910; // int64 ()
/// The same for the cash on hand.
const CASH_GETTER_RVA: usize = 0x00B7_C9E0; // int64 ()

/// Paying the character's own inventory (Kerosene's `credit`; the method
/// is worldsmith's, by worldsmithh and the worldsmith contributors,
/// GPL-3.0-or-later): the ped reference's entity, its inventory, and the
/// title's own payment call, which creates the cash item when there is
/// none.
const PED_ENTITY_RVA: usize = 0x0526_E340; // entity* (const 16-byte ped reference*)
const INVENTORY_CASH_RVA: usize = 0x00B7_CA10; // int64 (inventory*)
const PAY_RVA: usize = 0x011F_C930; // void (query, u32* transaction, u32 item, i64 amount, u32 reason, const u8* flags)

/// Pocket cash is capped by the title at $20,000 per character.
pub const CASH_CAP: i64 = 20_000;

/// The deposit transaction (Kerosene's `kBankPaySigs` block): the
/// steps the title's own cash credit takes, with the bank's currency
/// definition handed to the slot search so the money is booked as a
/// bank deposit.
const NEW_TRANSACTION_RVA: usize = 0x02EC_2410; // tx* (query, u32 reason, u8 flags, u32 zero)
const FIND_SLOTS_RVA: usize = 0x008F_8C70; // u8 (query, u32 item, i64 amount, SlotList*, definition*, null)
const MAKE_CHANGE_RVA: usize = 0x02EB_A520; // void (change*, u32 item, i64, slot*, u32 slot id, u8, u32 reason, u8 id[16]*, u64, u8)
const ADD_CHANGE_RVA: usize = 0x015A_4F20; // void (tx*, change*, u8 flags)
const FREE_CHANGE_RVA: usize = 0x00BF_E920; // void (change*)
const COMMIT_RVA: usize = 0x00DA_ABA0; // void (query, u32* transaction, tx**): the title owns the tx from here
const FREE_RVA: usize = 0x04D9_C130; // void (void*): the heap a moved slot list is given back to
const NO_ITEM_ID_RVA: usize = 0x0ABB_6900; // 16 bytes: the instance id the title uses for "a new item"
const NO_TRANSACTION_RVA: usize = 0x0AB3_CD80; // u32: the transaction id the title uses for "none"
const TX_CHANGES_OFF: usize = 0x16C; // tx -> u32 how many changes it holds
const SLOT_SIZE: usize = 0x38;
/// inventory -> its transaction query.
const QUERY_OFF: usize = 0x198;
/// The reason the title files a cash credit under.
const PAY_REASON: u32 = 0xBC94_03C8;

/// The currency hash of the bank bucket (VISE's PATHSET_PLAYER_CURRENCY_BANK).
pub const BANK_BUCKET: u32 = 0x545A_A73A;

/// joaat("currency_cash"): the item type the slot search is asked for.
const MONEY_ITEM: u32 = 0x7C40_7083;

/// The most the bank is set to (VISE's cap, Kerosene's `kBuckMeCap`;
/// the account's own tier limit — which grows with the story — applies
/// first, and the slot search answers it).
pub const BANK_CAP: i64 = 999_999_999;

/// The first bytes of every title function used, recorded on 1.0.2.1 —
/// a single mismatch locks the feature, the same stance MetaPed takes.
const SIGS: [(usize, [u8; 12]); 15] = [
    (
        CASH_GETTER_RVA,
        [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x4D, 0xA4, 0xFD, 0x09, 0x48],
    ),
    (
        PED_ENTITY_RVA,
        [0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0x86, 0x8F, 0x1C, 0xFB, 0x48, 0x85],
    ),
    (
        INVENTORY_CASH_RVA,
        [0x48, 0x85, 0xC9, 0x74, 0x10, 0xBA, 0x83, 0x70, 0x40, 0x7C, 0x41, 0xB8],
    ),
    (
        PAY_RVA,
        [0x4D, 0x85, 0xC9, 0x0F, 0x8F, 0xA7, 0x7E, 0xCC, 0x01, 0x8B, 0x05, 0x41],
    ),
    (
        ENTITY_FROM_HANDLE_RVA,
        [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xC0],
    ),
    (
        BANK_GETTER_RVA,
        [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x1D, 0xA5, 0xFD, 0x09, 0x48],
    ),
    (
        READY_RVA,
        [0x48, 0x89, 0xD0, 0x48, 0x85, 0xD2, 0x74, 0x0A, 0x89, 0xCA, 0x48, 0x89],
    ),
    (
        CURRENCY_DEF_RVA,
        [0x56, 0x48, 0x8B, 0x05, 0x58, 0xE8, 0x87, 0x07, 0x48, 0x85, 0xC0, 0x74],
    ),
    (
        NEW_TRANSACTION_RVA,
        [0x48, 0x83, 0xEC, 0x28, 0x89, 0xD0, 0x48, 0x8D, 0x54, 0x24, 0x27, 0x44],
    ),
    (
        FIND_SLOTS_RVA,
        [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81],
    ),
    (
        MAKE_CHANGE_RVA,
        [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x48],
    ),
    (
        ADD_CHANGE_RVA,
        [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x18, 0x02, 0x00, 0x00],
    ),
    (
        FREE_CHANGE_RVA,
        [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48],
    ),
    (
        COMMIT_RVA,
        [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xD6, 0x49, 0x8B],
    ),
    (
        FREE_RVA,
        [0xE9, 0x1B, 0x00, 0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC],
    ),
];

// The signatures the calls below marshal, kept as the ABI's
// documentation — the calls themselves go through the vehguard's
// integer slots now.
#[allow(dead_code)]
type ReadyFn = unsafe extern "win64" fn(u32, u64) -> u32;
#[allow(dead_code)]
type CurrencyDefFn = unsafe extern "win64" fn(u32) -> usize;
#[allow(dead_code)]
type EntityFromHandleFn = unsafe extern "win64" fn(u32) -> usize;
#[allow(dead_code)]
type BalanceFn = unsafe extern "win64" fn() -> i64;
#[allow(dead_code)]
type NewTransactionFn = unsafe extern "win64" fn(usize, u32, u8, u32) -> usize;
#[allow(dead_code)]
type FindSlotsFn = unsafe extern "win64" fn(usize, u32, i64, *mut SlotList, usize, usize) -> u8;
#[allow(dead_code)]
type MakeChangeFn = unsafe extern "win64" fn(*mut u8, u32, i64, usize, u32, u8, u32, *const u8, u64, u8);
#[allow(dead_code)]
type AddChangeFn = unsafe extern "win64" fn(usize, *mut u8, u8);
#[allow(dead_code)]
type FreeChangeFn = unsafe extern "win64" fn(*mut u8);
#[allow(dead_code)]
type CommitFn = unsafe extern "win64" fn(usize, *mut u32, *mut usize);
#[allow(dead_code)]
type FreeFn = unsafe extern "win64" fn(*mut u8);
#[allow(dead_code)]
type DeleteTransactionFn = unsafe extern "win64" fn(usize, u32);

/// The list the slot search fills: it starts on its own four inline
/// slots and moves to the title's heap when there are more — capacity
/// at +0, count at +4, the data pointer at +8, the inline slots at
/// +0x10 (Kerosene's `SlotList`, exact).
#[repr(C, align(16))]
struct SlotList {
    capacity: u32,
    count: u32,
    data: *mut u8,
    own: [u8; 4 * SLOT_SIZE],
}

/// The change record the title fills, zeroed first as #125 does.
#[repr(align(16))]
struct Change([u8; 0x200]);

/// The "a new item" instance id copied out of the title's data,
/// 16-aligned as Kerosene keeps it.
#[repr(align(16))]
struct ItemId([u8; 16]);

/// What a deposit attempt answers: the transaction is filed — the
/// title books it on its own time, the confirmation watch tells — or
/// why it could not be. `Taken` carries what the slots said the
/// account has room for: the account's tier limit can make it less
/// than the deposit asked.
pub enum Deposit {
    Taken(i64),
    NotReady,
    Refused,
    Full,
}

/// The checked image and the routines Kerosene's research gives for it.
pub struct Wallet {
    base: usize,
}

impl Wallet {
    /// The routines of build 1.0.2.1, checked by image size and first
    /// bytes — the same gate MetaPed's removal routines pass.
    pub fn checked(base: usize, size: u32) -> Result<Self, String> {
        if size != IMAGE_SIZE {
            return Err("Not in this executable: bank editing needs game build 1.0.2.1.".into());
        }
        for (rva, expected) in SIGS {
            let ok = mem::read_vec(base + rva, expected.len())
                .is_some_and(|bytes| bytes == expected);
            if !ok {
                return Err(format!(
                    "Not in this executable: the title's deposit code at {rva:#x} was not found."
                ));
            }
        }
        Ok(Self { base })
    }

    /// The local player's physical entity, the way Kerosene resolves
    /// it: the information global's pointer, the ped handle at its
    /// +0x9C, the title's entity lookup.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    pub unsafe fn player_entity(&self) -> Result<usize, String> {
        let info = mem::read_u64(self.base + INFO_RVA).ok_or("the player information is unreadable")?;
        if info == 0 {
            return Err("Not yet: there is no player in the world.".into());
        }
        let handle = mem::read_u32(info as usize + HANDLE_OFF).unwrap_or(0);
        if handle == 0 {
            return Err("Not yet: there is no player in the world.".into());
        }
        // SAFETY: forwarded from this function's contract; a verified
        // title routine answering its own entity table, behind the vehguard.
        let entity = unsafe {
            super::vehguard::guarded4(self.base + ENTITY_FROM_HANDLE_RVA, u64::from(handle), 0, 0, 0)
        } as usize;
        (entity > 0x10000)
            .then_some(entity)
            .ok_or_else(|| "the player's entity was not found".into())
    }

    /// The bank balance as the title itself counts it.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    pub unsafe fn bank_balance(&self) -> i64 {
        // SAFETY: forwarded from this function's contract, behind the vehguard.
        unsafe { super::vehguard::guarded4(self.base + BANK_GETTER_RVA, 0, 0, 0, 0) as i64 }
    }

    /// The cash on hand as the title itself counts it.
    ///
    /// # Safety
    /// On a title thread.
    pub unsafe fn cash_balance(&self) -> i64 {
        // SAFETY: signature-checked above, takes nothing.
        unsafe { super::vehguard::guarded4(self.base + CASH_GETTER_RVA, 0, 0, 0, 0) as i64 }
    }

    /// Pays `amount` into the wallet of the character `ped` (the natives'
    /// two-cell reference), through the title's own payment call.
    ///
    /// # Safety
    /// On a title script thread; `ped` is the player's reference of this
    /// frame.
    pub unsafe fn pay_cash(&self, ped: [u64; 2], amount: i64) -> Result<(), String> {
        #[repr(align(16))]
        struct Ref([u64; 2]);
        let reference = Ref(ped);
        // SAFETY: signature-checked title routines; every pointer is read
        // with the checked memory reader before it is passed on.
        unsafe {
            let entity = super::vehguard::guarded4(
                self.base + PED_ENTITY_RVA,
                reference.0.as_ptr() as u64,
                0,
                0,
                0,
            ) as usize;
            // The port's memory is not the console build's: every
            // answer of a title routine is a suspect, never a proof.
            // A small integer, a hash or a counter mistaken for an
            // address is exactly what the crash reports showed read
            // as a pointer — plausible_ptr turns them all away.
            let handle = if mem::plausible_ptr(entity) {
                mem::read_u32(entity + HANDLE_OFF).unwrap_or(0)
            } else {
                0
            };
            if handle == 0 {
                return Err("this character has no wallet of its own".into());
            }
            let inventory = super::vehguard::guarded4(
                self.base + ENTITY_FROM_HANDLE_RVA,
                u64::from(handle),
                0,
                0,
                0,
            ) as usize;
            if !mem::plausible_ptr(inventory) {
                return Err("this character has no wallet of its own".into());
            }
            let (Some(id), Some(storage), Some(query)) = (
                mem::read_u32(inventory + 0x0C),
                mem::read_u64(inventory + 0x10),
                mem::read_u64(inventory + QUERY_OFF),
            ) else {
                return Err("the inventory could not be read".into());
            };
            if !mem::plausible_ptr(query as usize) || mem::read_u64(query as usize).is_none() {
                return Err("Not yet: the inventory isn't ready.".into());
            }
            if super::vehguard::guarded4(self.base + READY_RVA, u64::from(id), storage, 0, 0) as u32
                == 0
            {
                return Err("Not yet: the inventory isn't ready.".into());
            }
            let Some(none) = mem::read_u32(self.base + NO_TRANSACTION_RVA) else {
                return Err("the transaction sentinel is unreadable".into());
            };
            let mut transaction = none;
            let flags: u8 = 0;
            super::vehguard::guarded6(
                self.base + PAY_RVA,
                query,
                std::ptr::from_mut::<u32>(&mut transaction) as u64,
                u64::from(MONEY_ITEM),
                amount as u64,
                u64::from(PAY_REASON),
                std::ptr::from_ref::<u8>(&flags) as u64,
            );
            if transaction == none {
                return Err("the game didn't take the payment".into());
            }
        }
        Ok(())
    }

    /// Files a deposit of `amount` into the bank account through the
    /// title's own transaction system — Kerosene's `guardedBankPay`,
    /// exact: a new transaction, the slot search told the bank's
    /// currency definition, one zeroed change record per slot, then
    /// the commit, or the transaction's own destructor when nothing
    /// fits. Nothing of the title's is written by hand: the buffers
    /// are this module's own stack memory and every write into the
    /// account is the title's.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call. `entity` is the
    /// resolved player entity the inventory functions understand.
    pub unsafe fn deposit(&self, entity: usize, amount: i64) -> Result<Deposit, String> {
        let Some(id) = mem::read_u32(entity + 0x0C) else {
            return Err("the inventory identity could not be read".into());
        };
        let Some(storage) = mem::read_u64(entity + 0x10) else {
            return Err("the inventory storage could not be read".into());
        };
        let Some(query) = mem::read_u64(entity + QUERY_OFF) else {
            return Err("the transaction query could not be read".into());
        };
        let query = query as usize;
        if query < 0x10000 {
            return Err("Not yet: the inventory's transaction query isn't there.".into());
        }
        // SAFETY: forwarded from this function's contract; a verified
        // title routine asked about the inventory's own identity,
        // behind the vehguard.
        if unsafe { super::vehguard::guarded4(self.base + READY_RVA, u64::from(id), storage, 0, 0) } == 0 {
            return Ok(Deposit::NotReady);
        }
        // SAFETY: as above, behind the vehguard; the bank's bucket
        // hash is one the currency table holds.
        let definition = unsafe {
            super::vehguard::guarded4(self.base + CURRENCY_DEF_RVA, u64::from(BANK_BUCKET), 0, 0, 0)
        } as usize;
        if definition == 0 {
            return Ok(Deposit::Refused);
        }
        let Some(none) = mem::read_u32(self.base + NO_TRANSACTION_RVA) else {
            return Err("the transaction sentinel is unreadable".into());
        };
        let mut transaction = none;
        // SAFETY: as above, behind the vehguard; the exact arguments
        // Kerosene passes, r9 zeroed as #125 found.
        let mut tx = unsafe {
            super::vehguard::guarded4(self.base + NEW_TRANSACTION_RVA, query as u64, u64::from(PAY_REASON), 0, 0)
        } as usize;
        if tx == 0 {
            return Ok(Deposit::Refused);
        }
        let mut slots = SlotList {
            capacity: 4,
            count: 0,
            data: std::ptr::null_mut(),
            own: [0; 4 * SLOT_SIZE],
        };
        slots.data = slots.own.as_mut_ptr();
        // SAFETY: as above, behind the vehguard; the list is this
        // module's own memory, the amount positive, the definition the
        // bank's.
        let found = unsafe {
            super::vehguard::guarded6(
                self.base + FIND_SLOTS_RVA,
                query as u64,
                u64::from(MONEY_ITEM),
                amount as u64,
                std::ptr::from_mut::<SlotList>(&mut slots) as u64,
                definition as u64,
                0,
            )
        } != 0;
        let mut fits: i64 = 0;
        if found && !slots.data.is_null() {
            let mut id16 = ItemId([0; 16]);
            if mem::read(self.base + NO_ITEM_ID_RVA, &mut id16.0) {
                for k in 0..slots.count.min(64) {
                    let slot = slots.data.wrapping_add(k as usize * SLOT_SIZE) as usize;
                    let slot_id = mem::read_u32(slot + 0x30).unwrap_or(0);
                    let part = mem::read_u64(slot + 0x20).unwrap_or(0) as i64;
                    let occupied = mem::read_u64(slot).unwrap_or(0) != 0
                        && mem::read_u64(slot + 8).unwrap_or(0) != 0;
                    if slot_id == 0 || !occupied || part <= 0 {
                        continue;
                    }
                    let mut change = Change([0; 0x200]);
                    // SAFETY: as above; the change record is this
                    // module's own, zeroed as #125 found, the instance
                    // id the title's "a new item" one, and the record
                    // is added and freed exactly the way the title's
                    // own credit does.
                    // SAFETY: as above, all three behind the vehguard —
                    // the change record is this module's own, zeroed as
                    // #125 found, the instance id the title's "a new
                    // item" one, and the record is added and freed
                    // exactly the way the title's own credit does.
                    unsafe {
                        super::vehguard::guarded10(
                            self.base + MAKE_CHANGE_RVA,
                            change.0.as_mut_ptr() as u64,
                            u64::from(MONEY_ITEM),
                            part as u64,
                            slot as u64,
                            [
                                u64::from(slot_id),
                                0,
                                u64::from(PAY_REASON),
                                id16.0.as_ptr() as u64,
                                0,
                                1,
                            ],
                        );
                        super::vehguard::guarded4(
                            self.base + ADD_CHANGE_RVA,
                            tx as u64,
                            change.0.as_mut_ptr() as u64,
                            0,
                            0,
                        );
                        super::vehguard::guarded4(self.base + FREE_CHANGE_RVA, change.0.as_mut_ptr() as u64, 0, 0, 0);
                    }
                    fits += part;
                }
            }
        }
        let changes = mem::read_u32(tx + TX_CHANGES_OFF).unwrap_or(0);
        if changes != 0 {
            // SAFETY: as above, behind the vehguard; the title owns
            // the transaction from here — it is never touched again.
            unsafe {
                super::vehguard::guarded4(
                    self.base + COMMIT_RVA,
                    query as u64,
                    std::ptr::from_mut::<u32>(&mut transaction) as u64,
                    std::ptr::from_mut::<usize>(&mut tx) as u64,
                    0,
                )
            };
        } else {
            // Nothing fit: the transaction is destroyed through its
            // own vtable (slot 3), the way the title's credit does.
            if let Some(vtable) = mem::read_u64(tx)
                && vtable > 0x10000
                && let Some(delete) = mem::read_u64(vtable as usize + 0x18)
                && delete > 0x10000
            {
                // SAFETY: as above, behind the vehguard; the vtable
                // entry of a transaction nothing was added to.
                unsafe { super::vehguard::guarded4(delete as usize as u64 as usize, tx as u64, 1, 0, 0) };
            }
        }
        if !slots.data.is_null() && slots.data != slots.own.as_mut_ptr() {
            // SAFETY: as above, behind the vehguard; the list moved to
            // the title's heap is given back to it.
            unsafe { super::vehguard::guarded4(self.base + FREE_RVA, slots.data as u64, 0, 0, 0) };
        }
        if transaction != none {
            return Ok(Deposit::Taken(fits));
        }
        if found && slots.count > 0 && fits == 0 {
            return Ok(Deposit::Full);
        }
        Ok(Deposit::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::{SLOT_SIZE, SIGS, SlotList};

    #[test]
    fn the_slot_list_layout_is_the_titles() {
        assert_eq!(std::mem::offset_of!(SlotList, capacity), 0);
        assert_eq!(std::mem::offset_of!(SlotList, count), 4);
        assert_eq!(std::mem::offset_of!(SlotList, data), 8);
        assert_eq!(std::mem::offset_of!(SlotList, own), 0x10);
        assert_eq!(std::mem::align_of::<SlotList>(), 16);
        assert!(std::mem::size_of::<SlotList>() >= 0x10 + 4 * SLOT_SIZE);
    }

    #[test]
    #[ignore]
    fn the_deposit_signatures_match_the_real_build() {
        use windows_sys::Win32::System::LibraryLoader::{
            DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW,
        };
        let path: Vec<u16> = "E:/GTA 6/GTA6.Xbox.v1.0.2.1-CYBERLEEK/game_scarlett_master.exe"
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: mapped without running anything of it, only read.
        let module = unsafe {
            LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES)
        };
        assert!(!module.is_null(), "game_scarlett_master.exe not loadable here");
        let base = module as usize;
        for (rva, expected) in SIGS {
            // SAFETY: the signature window is inside the mapped image
            // for every rva recorded of this build.
            let bytes = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, 12) };
            assert_eq!(bytes, expected, "signature at {rva:#x}");
        }
    }
}
