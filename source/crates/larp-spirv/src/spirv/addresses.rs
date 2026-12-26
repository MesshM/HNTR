use super::Addresses;
use super::lower::LoweringCtx;
use super::ops::*;

pub(crate) const TITLE_HIGH_WORD: u32 = 0x1f;

/// HNTR: on the card address of a store: its title page has no copy. No card address is this high.
const NO_COPY: u64 = 1 << 63;

impl LoweringCtx<'_> {
    fn reads_can_leave_the_title(&self) -> bool {
        self.opts.target.addresses == Addresses::Identity && self.harness.is_none() && self.title_space()
    }

    pub(super) fn buffer_high_word(&self, writes: bool) -> u32 {
        if !writes && self.reads_can_leave_the_title() { 0x3FFF_0000 | TITLE_HIGH_WORD } else { 0x3FFF_FFFF }
    }

    pub(super) fn scalar_load_base(&mut self, pointer: u32) -> u32 {
        let ty = self.b.ty_u64();
        let pointer = if self.reads_can_leave_the_title() {
            let word = self.b.ty_u32();
            let (low, high) = self.unpack_u64(pointer);
            let keep = self.b.const_u32(TITLE_HIGH_WORD);
            let high = self.b.emit_res(OP_BITWISE_AND, word, &[high, keep]);
            self.pack_u64(low, high)
        } else {
            pointer
        };
        let align = self.b.const_u64(!3);
        self.b.emit_res(OP_BITWISE_AND, ty, &[pointer, align])
    }

    pub(crate) fn title_va(&mut self, address: u32, bytes: u64) -> u32 {
        match self.opts.target.addresses {
            Addresses::Identity => address,
            Addresses::Rebased | Addresses::Direct => self.rebased(address, bytes),
        }
    }

    pub(crate) fn title_va_bytes(&mut self, address: u32, bytes_u64: u32) -> u32 {
        match self.opts.target.addresses {
            Addresses::Identity => address,
            Addresses::Rebased | Addresses::Direct => self.rebased_checked_bytes(address, bytes_u64).0,
        }
    }

    pub(crate) fn title_va_checked(&mut self, address: u32, bytes: u64) -> (u32, u32) {
        let bool_ty = self.b.ty_bool();
        let zero = self.b.const_u64(0);
        let non_zero = self.b.emit_res(OP_I_NOT_EQUAL, bool_ty, &[address, zero]);
        match self.opts.target.addresses {
            Addresses::Identity => (address, non_zero),
            Addresses::Rebased | Addresses::Direct => {
                let (rebased, inside) = self.rebased_checked(address, bytes);
                let valid = self.b.emit_res(OP_LOGICAL_AND, bool_ty, &[non_zero, inside]);
                (rebased, valid)
            }
        }
    }

    pub(crate) fn memory_va(&mut self, address: u32, bytes: u64) -> u32 {
        if self.harness.is_some() { address } else { self.title_va(address, bytes) }
    }

    pub(super) fn arena_and_size(&mut self) -> (u32, u32) {
        if self.opts.target.addresses == Addresses::Direct {
            (self.b.const_u64(0), self.b.const_u64(1 << 37))
        } else {
            self.b.arena_and_size()
        }
    }

    fn rebased(&mut self, address: u32, bytes: u64) -> u32 {
        self.rebased_checked(address, bytes).0
    }

    fn rebased_checked(&mut self, address: u32, bytes: u64) -> (u32, u32) {
        let bytes_u64 = self.b.const_u64(bytes.max(1));
        self.rebased_checked_bytes(address, bytes_u64)
    }

    fn rebased_checked_bytes(&mut self, address: u32, bytes: u32) -> (u32, u32) {
        let u64_ty = self.b.ty_u64();
        let (offset, inside) = self.arena_offset(address, bytes);
        if self.opts.target.addresses == Addresses::Direct {
            return (offset, inside);
        }
        let (arena, _) = self.arena_and_size();
        let addr = self.b.emit_res(OP_I_ADD, u64_ty, &[arena, offset]);
        (addr, inside)
    }

    pub(super) fn arena_offset(&mut self, address: u32, bytes: u32) -> (u32, u32) {
        let u64_ty = self.b.ty_u64();
        let bool_ty = self.b.ty_bool();
        let (_, size) = self.arena_and_size();
        let last = self.b.emit_res(OP_I_SUB, u64_ty, &[size, bytes]);
        let inside = self.b.emit_res(OP_U_LESS_THAN_EQUAL, bool_ty, &[address, last]);
        let inside = if self.opts.target.addresses == Addresses::Direct {
            let fits = self.b.emit_res(OP_U_LESS_THAN_EQUAL, bool_ty, &[bytes, size]);
            self.b.emit_res(OP_LOGICAL_AND, bool_ty, &[inside, fits])
        } else {
            inside
        };
        let zero = self.b.const_u64(0);
        (self.b.select(u64_ty, inside, address, zero), inside)
    }

    pub(crate) fn title_ptr(&mut self, address: u32, ty: u32, bytes: u64, tag: u32) -> u32 {
        let at = self.title_va(address, bytes);
        self.card_ptr(at, ty, tag)
    }

    /// HNTR: title memory is scattered copies, not one block. The block is declared at address 0,
    /// so `at` is a title address here. The directory holds a card address for each 64 KiB page
    /// (0: no copy; its last entry stays 0), then the addresses of a page of zeros, of a page
    /// for stores that go nowhere, and of the faults: dword 0 a sink, then page numbers.
    /// Gives the card address; for `stores`, with [`NO_COPY`] set where the page has none. One
    /// function a program for each kind: in line, the search was most of a program's words.
    fn through_directory(&mut self, at: u32, stores: bool) -> u32 {
        const PAGES: u64 = 1 << 21;
        const FAULTS: u64 = 4096;
        let u64_ty = self.b.ty_u64();
        if let Some(f) = self.directory_fns[usize::from(stores)] {
            return self.b.func_call(u64_ty, f, &[at]);
        }
        let (u32_ty, bool_ty) = (self.b.ty_u32(), self.b.ty_bool());
        let name = if stores { "title store address" } else { "title load address" };
        let (helper, p) = self.begin_helper(name, u64_ty, &[u64_ty]);
        let title = p[0];
        let globals = self.b.indexed_globals_var();
        let member = self.b.ty_ptr(SC_UNIFORM, u64_ty);
        let seven = self.b.const_u32(7);
        let member = self.b.access_chain(member, globals, &[seven]);
        let directory = self.b.load(u64_ty, member);
        let entry = |ctx: &mut Self, page: u32| {
            let three = ctx.b.const_u64(3);
            let offset = ctx.b.emit_res(OP_SHIFT_LEFT_LOGICAL, u64_ty, &[page, three]);
            let at = ctx.b.emit_res(OP_I_ADD, u64_ty, &[directory, offset]);
            let ptr = ctx.raw_ptr(at, u64_ty, 8);
            ctx.b.load_aligned(u64_ty, ptr, 8)
        };
        let (shift, last) = (self.b.const_u64(16), self.b.const_u64(PAGES - 1));
        let page = self.b.emit_res(OP_SHIFT_RIGHT_LOGICAL, u64_ty, &[title, shift]);
        let page = self.b.glsl(u64_ty, GLSL_U_MIN, &[page, last]);
        let copy = entry(self, page);
        let zero = self.b.const_u64(0);
        let missing = self.b.emit_res(OP_I_EQUAL, bool_ty, &[copy, zero]);
        // An initial value must be a constant.
        let found = self.b.temp_var(u64_ty, zero);
        self.b.store(found, copy);
        let none = self.open_if(missing);
        let instead = self.b.const_u64(PAGES + u64::from(stores));
        let mut instead = entry(self, instead);
        if stores {
            let flag = self.b.const_u64(NO_COPY);
            instead = self.b.emit_res(OP_BITWISE_OR, u64_ty, &[instead, flag]);
        }
        self.b.store(found, instead);
        if !stores {
            // Page 0 is where accesses that are off point: no fault.
            let named = self.b.emit_res(OP_I_NOT_EQUAL, bool_ty, &[page, zero]);
            let at = self.b.const_u64(PAGES + 2);
            let faults = entry(self, at);
            let page32 = self.b.emit_res(OP_U_CONVERT, u32_ty, &[page]);
            let (places, one, two) = (self.b.const_u64(FAULTS - 1), self.b.const_u64(1), self.b.const_u64(2));
            let place = self.b.emit_res(OP_U_MOD, u64_ty, &[page, places]);
            let place = self.b.emit_res(OP_I_ADD, u64_ty, &[place, one]);
            let place = self.b.select(u64_ty, named, place, zero);
            let place = self.b.emit_res(OP_SHIFT_LEFT_LOGICAL, u64_ty, &[place, two]);
            let place = self.b.emit_res(OP_I_ADD, u64_ty, &[faults, place]);
            let place = self.raw_ptr(place, u32_ty, 4);
            self.b.store_aligned(place, page32, 4);
        }
        self.close_if(none);
        let copy = self.b.load(u64_ty, found);
        let low = self.b.const_u64(0xffff);
        let rest = self.b.emit_res(OP_BITWISE_AND, u64_ty, &[title, low]);
        let card = self.b.emit_res(OP_I_ADD, u64_ty, &[copy, rest]);
        let f = self.end_helper(helper, card);
        self.directory_fns[usize::from(stores)] = Some(f);
        self.b.func_call(u64_ty, f, &[at])
    }

    /// The pointer a store or an atomic uses in place of `ptr`, so that a page without a copy
    /// never dirties the page of zeros; and whether the page has none.
    pub(super) fn stored_through(&mut self, ptr: u32) -> (u32, Option<u32>) {
        let Some(&(at, ty, tag)) = self.title_pointers.get(&ptr) else { return (ptr, None) };
        let (u64_ty, bool_ty) = (self.b.ty_u64(), self.b.ty_bool());
        let found = self.through_directory(at, true);
        let (flag, zero, rest) = (self.b.const_u64(NO_COPY), self.b.const_u64(0), self.b.const_u64(!NO_COPY));
        let missing = self.b.emit_res(OP_BITWISE_AND, u64_ty, &[found, flag]);
        let missing = self.b.emit_res(OP_I_NOT_EQUAL, bool_ty, &[missing, zero]);
        let at = self.b.emit_res(OP_BITWISE_AND, u64_ty, &[found, rest]);
        (self.raw_ptr(at, ty, tag), Some(missing))
    }

    /// Whether title memory goes through the page directory here.
    pub(super) fn paged(&self) -> bool {
        self.opts.target.addresses == Addresses::Rebased && self.harness.is_none()
    }

    /// Pointers to 32-bit words at title addresses `words`, each on the page of the first or of
    /// the last: two searches of the directory for all, where one a word was most of a large
    /// program. For loads.
    pub(super) fn word_pointers(&mut self, words: &[u32], tag: u32) -> Vec<u32> {
        let (u32_ty, u64_ty, bool_ty) = (self.b.ty_u32(), self.b.ty_u64(), self.b.ty_bool());
        if !self.paged() || words.len() < 3 {
            return words.iter().map(|&at| self.card_ptr(at, u32_ty, tag)).collect();
        }
        let (first, last) = (words[0], words[words.len() - 1]);
        let [to_first, to_last] = [first, last].map(|at| {
            let card = self.through_directory(at, false);
            self.b.emit_res(OP_I_SUB, u64_ty, &[card, at])
        });
        let page = self.b.const_u64(1 << 16);
        words
            .iter()
            .map(|&at| {
                let apart = self.b.emit_res(OP_BITWISE_XOR, u64_ty, &[at, first]);
                let same = self.b.emit_res(OP_U_LESS_THAN, bool_ty, &[apart, page]);
                let by = self.b.select(u64_ty, same, to_first, to_last);
                let card = self.b.emit_res(OP_I_ADD, u64_ty, &[at, by]);
                self.raw_ptr(card, u32_ty, tag)
            })
            .collect()
    }

    pub(crate) fn card_ptr(&mut self, at: u32, ty: u32, tag: u32) -> u32 {
        if self.opts.target.addresses != Addresses::Rebased {
            return self.raw_ptr(at, ty, tag);
        }
        let card = self.through_directory(at, false);
        let ptr = self.raw_ptr(card, ty, tag);
        self.title_pointers.insert(ptr, (at, ty, tag));
        ptr
    }

    fn raw_ptr(&mut self, at: u32, ty: u32, tag: u32) -> u32 {
        let blk_ty = self.b.ty_phys_buf_block(ty, tag);
        let blk_ptr_ty = self.b.ty_ptr(SC_PHYSICAL_STORAGE_BUFFER, blk_ty);
        let blk_ptr = self.b.emit_res(OP_CONVERT_U_TO_PTR, blk_ptr_ty, &[at]);
        let elem_ptr_ty = self.b.ty_ptr(SC_PHYSICAL_STORAGE_BUFFER, ty);
        let zero = self.b.const_u32(0);
        self.b.access_chain(elem_ptr_ty, blk_ptr, &[zero])
    }

    pub(crate) fn title_word(&mut self, address: u32) -> u32 {
        let u32_ty = self.b.ty_u32();
        self.title_ptr(address, u32_ty, 4, 4)
    }

    pub(crate) fn card_word(&mut self, at: u32) -> u32 {
        let u32_ty = self.b.ty_u32();
        self.card_ptr(at, u32_ty, 4)
    }
}
