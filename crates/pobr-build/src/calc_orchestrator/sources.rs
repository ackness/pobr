//! Write-only source assembly. Consuming the writer opens the derived-read phase.
//!
//! No Deref, ModDb access, aggregation queries, or session escape hatch is exposed.
//! Injection helpers accept this type; reservation and minion readers require the
//! completed CalculationSession returned by finish_sources.

use pobr_calc::Modifier;
use pobr_calc::calc::BuffSpec;
use pobr_data::item::{EquipmentSlot, Item, LimbSlot};
use pobr_data::monster::EnemyTier;
use pobr_data::source::SourceId;
use pobr_rules::ItemModSection;
use pobr_rules::ingest::passive::AllocatedNode;
use pobr_rules::ingest::skill_source::GemModSource;
use pobr_rules::parse::mod_parser::ParseError;
use pobr_rules::session::CalculationSession;

/// What became of a line of the build when a calculation received it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFate {
    /// Handed to the parser; its modifiers are stored under its source.
    Parsed,
    /// No rule parses it whole: it is among the calculation's unsupported lines.
    Unparsed,
    /// Taken before any modifier is stored, and read by what is named: the
    /// item's own defences or damage, gem levels, a jewel's radius.
    ReadBy(&'static str),
    /// Taken before any modifier is stored and left out of this calculation,
    /// for the reason named.
    LeftOut(&'static str),
}

/// A line of the build as a calculation received it: the source its
/// modifiers are stored under, and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedLine {
    pub source: SourceId,
    pub text: String,
    pub fate: LineFate,
}

/// The reader of gem level and quality bonuses, which no rule parses.
pub(crate) const GEM_PROPERTY_READER: &str = "gem levels and quality, settled before any modifier is stored (skill::resolve::gem_property_bonuses)";

/// The reader of the skills a passive node grants: they are socket groups of the build.
pub(crate) const GRANTED_SKILL_READER: &str =
    "the skill group of the granted skill (granted_skills::build_lists_granted_skill)";

impl ReceivedLine {
    /// An equipped item's lines, including items left out before source injection.
    pub(super) fn note_item(received: &mut Vec<Self>, slot: &str, item: &Item, fate: LineFate) {
        let holder = LineHolder::Slot(slot);
        for (section, texts) in [
            (ItemModSection::Implicit, &item.implicit_texts),
            (ItemModSection::Explicit, &item.modifier_texts),
            (ItemModSection::Enchant, &item.enchant_texts),
        ] {
            let source = holder.source(section);
            for text in pobr_rules::ingest::item::join_known_wrapped_modifiers(texts) {
                received.push(Self {
                    source: source.clone(),
                    text: text.into_owned(),
                    fate,
                });
            }
        }
    }
}

/// Whose lines arrive: an equipped item or limb, by its slot id, each of
/// whose sections is a source of its own; or a jewel, all of whose lines are
/// attributed to it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum LineHolder<'a> {
    Slot(&'a str),
    Jewel(&'a SourceId),
}

impl LineHolder<'_> {
    /// The source the lines of `section` are stored under, as item ingest names it.
    pub fn source(self, section: ItemModSection) -> SourceId {
        match self {
            Self::Slot(slot) => SourceId::new(
                section.source_kind(),
                format!("item.{slot}.{}", section.id_suffix()),
            ),
            Self::Jewel(source) => source.clone(),
        }
    }
}

/// The sections of `item`'s lines.
pub(crate) fn item_sections_mut(item: &mut Item) -> [(ItemModSection, &mut Vec<String>); 3] {
    [
        (ItemModSection::Implicit, &mut item.implicit_texts),
        (ItemModSection::Explicit, &mut item.modifier_texts),
        (ItemModSection::Enchant, &mut item.enchant_texts),
    ]
}

pub(super) struct SourceWriter {
    session: CalculationSession,
    /// The lines received, once [`Self::keep_received_lines`] asked for them.
    received: Option<Vec<ReceivedLine>>,
}

impl SourceWriter {
    pub fn new(session: CalculationSession) -> Self {
        Self {
            session,
            received: None,
        }
    }

    pub fn finish_sources(self) -> CalculationSession {
        self.session
    }

    /// Keeps every line received from here on with what became of it, for a
    /// diagnosis ([`Self::received_lines`]). A plain calculation keeps none.
    pub fn keep_received_lines(&mut self) {
        self.received = Some(Vec::new());
    }

    /// The lines received since [`Self::keep_received_lines`], in order.
    pub fn received_lines(&mut self) -> Vec<ReceivedLine> {
        self.received.take().unwrap_or_default()
    }

    /// Notes that `text` of `source` arrived and what became of it, when
    /// lines are kept.
    pub fn note_line(&mut self, source: &SourceId, text: &str, fate: LineFate) {
        if let Some(received) = &mut self.received {
            received.push(ReceivedLine {
                source: source.clone(),
                text: text.to_string(),
                fate,
            });
        }
    }

    /// Notes each line of `item` in `slot` as handed to the parser.
    fn note_item_lines(&mut self, slot: &str, item: &Item) {
        if let Some(received) = &mut self.received {
            ReceivedLine::note_item(received, slot, item, LineFate::Parsed);
        }
    }

    pub fn add_modifiers(&mut self, modifiers: impl IntoIterator<Item = Modifier>) {
        self.session.add_modifiers(modifiers)
    }

    pub fn add_modifier_texts(
        &mut self,
        texts: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<(), ParseError> {
        self.session.add_modifier_texts(texts)
    }

    pub fn add_item_ingest(
        &mut self,
        slot: EquipmentSlot,
        item: &Item,
        ingest: pobr_rules::ItemIngest,
    ) {
        self.note_item_lines(slot.id(), item);
        self.session.add_modifiers(ingest.modifiers);
        for text in ingest.unsupported {
            self.session.record_unsupported_modifier_text(text);
        }
    }

    pub fn add_limb(&mut self, slot: LimbSlot, item: &Item) -> Result<(), ParseError> {
        self.note_item_lines(slot.id(), item);
        self.session.add_limb(slot, item)
    }

    pub fn add_utility_base(
        &mut self,
        slot: &str,
        item: &Item,
        base: &pobr_data::catalog::UtilityBaseStats,
    ) {
        self.session.add_utility_base(slot, item, base);
    }

    pub fn add_inactive_utility_properties(&mut self, slot: &str, item: &Item) {
        self.session.add_inactive_utility_properties(slot, item);
    }

    pub fn add_flask_charm(&mut self, slot: &str, item: &Item) {
        if self.received.is_some() {
            let source = pobr_rules::ingest::item::flask_charm_source(slot);
            for text in item
                .implicit_texts
                .iter()
                .chain(&item.modifier_texts)
                .chain(&item.enchant_texts)
            {
                self.note_line(&source, text, LineFate::Parsed);
            }
        }
        self.session.add_flask_charm(slot, item)
    }

    pub fn add_passive_nodes(&mut self, nodes: &[AllocatedNode]) -> Result<(), ParseError> {
        if self.received.is_some() {
            for node in nodes {
                let source =
                    pobr_rules::ingest::passive::node_source(node.node_id.0, node.ascendancy);
                for text in
                    pobr_rules::ingest::item::join_known_wrapped_modifiers(&node.modifier_texts)
                {
                    let fate = if node.native.is_some() {
                        LineFate::ReadBy("PoBR native passive stat rule (rules::passive_stats)")
                    } else {
                        LineFate::Parsed
                    };
                    self.note_line(&source, text.as_ref(), fate);
                }
            }
        }
        self.session.add_passive_nodes(nodes)
    }

    pub fn record_native_passive_diagnostic(
        &mut self,
        issue: pobr_rules::ingest::passive::NativePassiveDiagnostic,
    ) {
        self.session.record_native_passive_diagnostic(issue);
    }

    pub fn add_skill_gem(&mut self, gem: &GemModSource) -> Result<(), ParseError> {
        self.session.add_skill_gem(gem)
    }

    pub fn add_support_gem(&mut self, gem: &GemModSource) -> Result<(), ParseError> {
        self.session.add_support_gem(gem)
    }

    pub fn add_party_buff_skill(&mut self, spec: pobr_calc::calc::session::PartyBuffSpec) {
        self.session.add_party_buff_skill(spec);
    }

    pub fn add_buff_skill(&mut self, spec: BuffSpec) {
        self.session.add_buff_skill(spec)
    }

    pub fn add_warcry_skill(&mut self, spec: pobr_calc::calc::WarcrySpec) {
        self.session.add_warcry_skill(spec)
    }

    pub fn set_multiplier(&mut self, name: impl Into<String>, value: f64) {
        self.session.set_multiplier(name, value)
    }

    pub fn set_condition(&mut self, name: impl Into<String>, value: bool) {
        self.session.set_condition(name, value)
    }

    pub fn config(&self) -> &pobr_calc::CalcConfig {
        self.session.config()
    }

    pub fn set_main_skill_level(&mut self, gem_level: u32, bonus_levels: u32) {
        self.session.set_main_skill_level(gem_level, bonus_levels)
    }

    pub fn set_keystone_mods(&mut self, map: std::collections::BTreeMap<String, Vec<Modifier>>) {
        self.session.set_keystone_mods(map)
    }

    pub fn set_hand_sources(
        &mut self,
        sources: Vec<pobr_calc::calc::HandSource>,
        double_hits: bool,
    ) {
        self.session.set_hand_sources(sources, double_hits)
    }

    pub fn setup_enemy(&mut self, level: u32, tier: EnemyTier) {
        self.session.setup_enemy(level, tier)
    }

    pub fn add_enemy_modifiers(&mut self, modifiers: impl IntoIterator<Item = Modifier>) {
        self.session.add_enemy_modifiers(modifiers)
    }

    pub fn apply_enemy_exposure(
        &mut self,
        elements: [bool; 3],
        magnitude: f64,
        source: Option<&str>,
    ) {
        self.session
            .apply_enemy_exposure_from(elements, magnitude, source)
    }

    pub fn record_unsupported_modifier_text(&mut self, text: String) {
        self.session.record_unsupported_modifier_text(text)
    }
}
