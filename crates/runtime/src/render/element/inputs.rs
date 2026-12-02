mod source;

use self::source::{
  LOOK, backdrop, boxless, content_editable, padding_start, parent_style, row_fill, starts_line,
};
use super::kept::{Query, Read, hashed};
use super::margin::{definite_height, definite_line, shrinks_around};
use super::query::{box_parent, insets, positioner, scroller};
use super::{Build, create, margin};
use crate::css::properties::{Display, Position, Prop};
use crate::css::value::units::FontUnits;
use crate::render::PageState;
use crate::render::layout::size::broken_image;
use crate::style;

type Lane = ([u32; 2], [u16; 2], u8);

mod mode {
  use super::Query;
  pub trait Observe {
    type Output<T>;
    fn read<T>(
      &self,
      query: Query,
      scope: impl FnOnce() -> usize,
      key: u64,
      value: T,
    ) -> Self::Output<T>;
  }
}
use mode::Observe;

impl Observe for &Build<'_> {
  type Output<T> = T;
  #[inline]
  fn read<T>(&self, query: Query, scope: impl FnOnce() -> usize, key: u64, value: T) -> T {
    self.record(query, scope(), key);
    value
  }
}

struct Replay;

impl Observe for Replay {
  type Output<T> = u64;
  #[inline]
  fn read<T>(&self, _: Query, _: impl FnOnce() -> usize, key: u64, _: T) -> u64 {
    key
  }
}

pub(super) struct Inputs<'b, 'a, M> {
  build: &'b Build<'a>,
  mode: M,
}

impl<'a, M: Observe> Inputs<'_, 'a, M> {
  pub(super) fn parent(&self, id: usize, prop: Prop) -> M::Output<Option<&'a str>> {
    let value = parent_style(self.build.doc, self.build.styles, id, prop);
    self.mode.read(
      Query::Parent(prop),
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn limited_parent(&self, parent: Option<usize>) -> M::Output<bool> {
    let value = parent.is_some_and(|parent| {
      let style = &self.build.styles.values[parent];
      style
        .get(Prop::HEIGHT)
        .and_then(|height| self.build.styles.lengths[parent].resolve(height, f32::NAN))
        .is_some_and(f32::is_finite)
        && [Prop::MIN_HEIGHT, Prop::MAX_HEIGHT]
          .into_iter()
          .any(|prop| {
            style.get(prop).is_some_and(|value| {
              crate::css::value::content_size(value) || value.starts_with("calc-size(")
            })
          })
    });
    self.mode.read(
      Query::LimitedParent,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn parent_font(&self, parent: usize) -> M::Output<(FontUnits, renderer::Font)> {
    let units = self.build.styles.lengths[parent].font;
    let face = style::font(&self.build.styles.values[parent]);
    self.mode.read(
      Query::ParentFont,
      || self.build.ancestors.len(),
      hashed((
        [units.em, units.ch, units.ex, units.cap, units.ic, units.lh].map(f32::to_bits),
        &face,
      )),
      (units, face),
    )
  }

  pub(super) fn flat_parent(&self, id: usize) -> M::Output<(Option<usize>, Option<Display>)> {
    let value = {
      let parent = box_parent(self.build.doc, self.build.styles, id);
      (
        parent,
        parent.and_then(|parent| self.build.styles.values[parent].display()),
      )
    };
    self.mode.read(
      Query::FlatParent,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn parent_padding(&self, parent: usize, width: f32) -> M::Output<(f32, bool)> {
    let value = padding_start(self.build.styles, parent, width);
    self.mode.read(
      Query::FlatParentPadding,
      || self.build.ancestors.len(),
      hashed((value.0.to_bits(), value.1)),
      value,
    )
  }

  pub(super) fn sticky_parent(&self, width: f32) -> M::Output<Option<(usize, [f32; 4])>> {
    let value = self.build.ancestors.last().map(|parent| {
      (
        parent,
        insets(self.build.doc, self.build.styles, parent, width),
      )
    });
    self.mode.read(
      Query::StickyParent,
      || self.build.ancestors.len(),
      hashed(value.map(|(parent, insets)| (parent, insets.map(f32::to_bits)))),
      value,
    )
  }

  pub(super) fn starts_line(&self, id: usize) -> M::Output<bool> {
    let value = starts_line(self.build, id);
    self.mode.read(
      Query::Break,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn viewport_overflow(&self, id: usize) -> M::Output<bool> {
    let value = margin::viewport_overflow(self.build.doc, self.build.styles, id);
    self.mode.read(
      Query::BodyOverflow,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn spliced(&self, id: usize) -> M::Output<bool> {
    let value = crate::render::inline::spliced(self.build.doc, self.build.styles, id);
    self.mode.read(
      Query::Spliced(id as u32),
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn positioner(&self, position: Position) -> M::Output<Option<usize>> {
    let value = positioner(position, self.build.ancestors.iter(), |node| {
      crate::render::effects::establishes(&self.build.styles.values[node])
    });
    self.mode.read(
      Query::Positioner(position == Position::Fixed),
      || {
        value
          .and_then(|id| self.build.ancestors.place(id))
          .map_or(1, |at| at + 1)
      },
      hashed(value),
      value,
    )
  }

  pub(super) fn backdrop(&self, id: usize) -> M::Output<Option<(usize, u32)>> {
    let value = backdrop(self.build.doc, self.build.styles, id);
    self.mode.read(
      Query::Backdrop(id as u32),
      || value.map_or(1, |(node, _)| self.build.scope_of(id, node)),
      hashed(value),
      value,
    )
  }

  pub(super) fn scroller<'s>(
    &self,
    id: usize,
    scrolls: &'s rustc_hash::FxHashMap<usize, renderer::ScrollRef>,
    escape: u8,
    below: bool,
  ) -> M::Output<Option<&'s renderer::ScrollRef>> {
    let ancestors = below
      .then_some(id)
      .into_iter()
      .chain(self.build.ancestors.iter());
    let parent = scroller(self.build.doc, self.build.styles, ancestors, escape);
    let handle = scrolls.get(&parent);
    self.mode.read(
      Query::Scroller(escape),
      || self.build.ancestors.place(parent).map_or(1, |at| at + 1),
      hashed((parent, handle.is_some())),
      handle,
    )
  }

  pub(super) fn turned(&self, id: usize) -> M::Output<Option<bool>> {
    let value = crate::render::layout::size::turned(self.build.doc, self.build.styles, id);
    self.mode.read(
      Query::Turned,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn rtl(&self, id: usize, block: usize) -> M::Output<bool> {
    let value = super::query::rtl(self.build.doc, self.build.styles, block);
    self.mode.read(
      Query::Rtl(block as u32),
      || {
        if block == 0 {
          0
        } else {
          self.build.scope_of(id, block)
        }
      },
      hashed(value),
      value,
    )
  }

  pub(super) fn editable(&self, id: usize) -> M::Output<bool> {
    let node = content_editable(self.build.doc, id);
    self.mode.read(
      Query::Editable,
      || node.map_or(1, |node| self.build.scope_of(id, node)),
      hashed(node.is_some()),
      node.is_some(),
    )
  }

  pub(super) fn svg(
    &self,
    id: usize,
    visit: impl FnMut(usize, Option<usize>),
  ) -> Option<M::Output<()>> {
    source::svg(self.build, id, visit)
      .map(|key| self.mode.read(Query::Uses(id as u32), || 1, key, ()))
  }

  pub(super) fn block(&self, dom: Option<&PageState>, id: usize) -> M::Output<Option<[f32; 2]>> {
    let value = self.build.block_size(dom, id);
    self.mode.read(
      Query::Block(id as u32),
      || 0,
      hashed(value.map(|size| size.map(f32::to_bits))),
      value,
    )
  }

  pub(super) fn scroll<'s>(
    &self,
    id: usize,
    handle: Option<&'s renderer::ScrollRef>,
  ) -> M::Output<Option<&'s renderer::ScrollRef>> {
    self.mode.read(
      Query::Scroll(id as u32),
      || 0,
      hashed(handle.map(renderer::ScrollRef::bars)),
      handle,
    )
  }

  pub(super) fn container_size(
    &self,
    dom: Option<&PageState>,
    id: usize,
  ) -> M::Output<Option<[f32; 2]>> {
    let value = dom
      .and_then(|dom| dom.layout.cull.widths.get(&id))
      .map(|&[width, height]| {
        let inline = self.build.styles.values[id].get(Prop::CONTAINER_TYPE) == Some("inline-size");
        [width, if inline { 0. } else { height }]
      });
    self.mode.read(
      Query::Width(id as u32),
      || 0,
      hashed(value.map(|size| size.map(f32::to_bits))),
      value,
    )
  }

  pub(super) fn grid_area(
    &self,
    dom: Option<&PageState>,
    id: usize,
  ) -> M::Output<Option<[f32; 2]>> {
    let value = dom.and_then(|dom| dom.layout.areas.get(&id).copied());
    self.mode.read(
      Query::Area(id as u32),
      || 0,
      hashed(value.map(|size| size.map(f32::to_bits))),
      value,
    )
  }

  pub(super) fn image(
    &self,
    dom: Option<&PageState>,
    id: usize,
  ) -> M::Output<(Option<[f32; 2]>, bool, bool)> {
    let dom = dom.filter(|_| !broken_image(&self.build.doc.nodes[id]));
    let image = dom.and_then(|dom| dom.media.images.get(&id));
    let vector = dom.and_then(|dom| dom.media.svg_images.get(&id));
    let natural = image
      .map(|image| {
        let density = if self.build.doc.nodes[id].tag.starts_with("::") {
          self.build.pixel_ratio
        } else {
          dom
            .and_then(|dom| dom.media.densities.get(&id).copied())
            .unwrap_or(1.)
        };
        let size = image.size();
        [
          size.width as u32 as f32 / density,
          size.height as u32 as f32 / density,
        ]
      })
      .or_else(|| vector.map(|(_, size)| *size))
      .or_else(|| dom?.transition.as_ref()?.size(id));
    let raster = image.is_some();
    let vector = vector.is_some();
    self.mode.read(
      Query::Image(id as u32),
      || 0,
      hashed((natural.map(|size| size.map(f32::to_bits)), raster, vector)),
      (natural, raster, vector),
    )
  }

  pub(super) fn look(&self, id: usize) -> M::Output<u32> {
    let value = self.build.doc.nodes[id].state & LOOK;
    self
      .mode
      .read(Query::Look(id as u32), || 0, hashed(value), value)
  }

  pub(super) fn boxless(&self, id: usize) -> M::Output<bool> {
    let found = boxless(self.build.doc, id);
    self.mode.read(
      Query::Boxless(id as u32),
      || found.map_or(0, |(node, _)| self.build.scope_of(id, node)),
      hashed(found.map(|(_, value)| value)),
      found.is_some_and(|(_, value)| value),
    )
  }

  pub(super) fn row_fill(&self, id: usize) -> M::Output<Option<renderer::Color>> {
    let value = row_fill(self.build.doc, self.build.styles, id);
    self.mode.read(
      Query::RowFill,
      || {
        let table = std::iter::successors(self.build.doc.nodes[id].parent, |&p| {
          self.build.doc.nodes[p].parent
        })
        .find(|&p| !(style::ROW..=style::FOOTER).contains(&style::role(self.build.styles, p)));
        table.map_or(0, |p| self.build.scope_of(id, p))
      },
      hashed(value.map(|fill| fill.to_array().map(f32::to_bits))),
      value,
    )
  }

  pub(super) fn collapsed(&self, id: usize) -> M::Output<bool> {
    let table = std::iter::successors(self.build.doc.nodes[id].parent, |&p| {
      self.build.doc.nodes[p].parent
    })
    .find(|&p| style::table_box(style::role(self.build.styles, p)));
    let value = table
      .is_some_and(|p| self.build.styles.values[p].get(Prop::BORDER_COLLAPSE) == Some("collapse"));
    self.mode.read(
      Query::Collapse,
      || table.map_or(0, |p| self.build.scope_of(id, p)),
      hashed(value),
      value,
    )
  }

  pub(super) fn lane(&self, id: usize, parent: Option<usize>) -> M::Output<Option<Lane>> {
    let value = parent
      .filter(|&p| style::table_box(style::role(self.build.styles, p)))
      .map(|_| create::grid::table_cell(self.build.doc, self.build.styles, id));
    self.mode.read(
      Query::Lane,
      || self.build.ancestors.len(),
      hashed(value),
      value,
    )
  }

  pub(super) fn value(&self, id: usize) -> M::Output<Option<&'a str>> {
    let value = self.build.doc.nodes[id].current_value();
    self
      .mode
      .read(Query::Value(id as u32), || 0, hashed(value), value)
  }

  pub(super) fn viewport(&self) -> M::Output<[f32; 2]> {
    let value = self.build.port;
    self.mode.read(
      Query::Viewport,
      || 0,
      hashed(value.map(f32::to_bits)),
      value,
    )
  }

  pub(super) fn theme(&self) -> M::Output<u32> {
    let value = crate::native::theme_state() & 1;
    self.mode.read(Query::Theme, || 0, hashed(value), value)
  }

  pub(super) fn line_base(&self, id: usize) -> M::Output<Option<bool>> {
    let value = definite_line(self.build.doc, self.build.styles, id);
    self
      .mode
      .read(Query::LineBase(id as u32), || 0, hashed(value), value)
  }

  pub(super) fn definite(&self, id: usize, parent: Option<usize>) -> M::Output<Option<bool>> {
    let value = definite_height(self.build.doc, self.build.styles, parent);
    self
      .mode
      .read(Query::Definite(id as u32), || 0, hashed(value), value)
  }

  pub(super) fn shrinks(&self, id: usize) -> M::Output<bool> {
    let value = shrinks_around(self.build.doc, self.build.styles, id);
    self
      .mode
      .read(Query::Shrinks(id as u32), || 0, hashed(value), value)
  }

  pub(super) fn margin_room(&self, id: usize) -> M::Output<f32> {
    let value = crate::render::inline::margin_room(self.build.doc, self.build.styles, id);
    self
      .mode
      .read(Query::Room(id as u32), || 0, hashed(value.to_bits()), value)
  }

  pub(super) fn user_select(&self, id: usize) -> M::Output<style::UserSelect> {
    let (mode, origin) = self.build.styles.user_select[id];
    self.mode.read(
      Query::UserSelect,
      || {
        let node = if origin == id {
          self.build.doc.nodes[id].parent.unwrap_or(id)
        } else {
          origin
        };
        self.build.scope_of(id, node)
      },
      hashed(mode as u8),
      mode,
    )
  }
}

impl<'a> Build<'a> {
  pub(super) fn inputs(&self) -> Inputs<'_, 'a, &Self> {
    Inputs {
      build: self,
      mode: self,
    }
  }

  fn scope_of(&self, id: usize, node: usize) -> usize {
    std::iter::successors(Some(node), |&node| self.doc.nodes[node].parent)
      .find_map(|node| {
        if node == id {
          Some(self.ancestors.len() + 1)
        } else {
          self.ancestors.place(node).map(|index| index + 1)
        }
      })
      .unwrap_or(0)
  }

  fn block_size(&self, dom: Option<&crate::render::PageState>, block: usize) -> Option<[f32; 2]> {
    dom
      .and_then(|dom| dom.layout.blocks.get(&block))
      .map(|bounds| [f32::from(bounds.size.width), f32::from(bounds.size.height)])
      .or_else(|| self.blocks.borrow().get(&block).copied())
  }

  #[inline(never)]
  fn record(&self, query: Query, scope: usize, value: u64) {
    renderer::count!(Reads);
    self.reads.borrow_mut().push(Read {
      query,
      value,
      scope: scope as u16,
      reader: self.ancestors.len() as u16,
    });
  }

  pub(super) fn replay(
    &self,
    id: usize,
    [width, _]: [f32; 2],
    dom: Option<&PageState>,
    read: &Read,
  ) -> bool {
    renderer::count!(Replays);
    let input = Inputs {
      build: self,
      mode: Replay,
    };
    let parent = |node| box_parent(self.doc, self.styles, node);
    let key = match read.query {
      Query::Parent(prop) => input.parent(id, prop),
      Query::LimitedParent => input.limited_parent(parent(id)),
      Query::ParentFont => input.parent_font(match self.doc.nodes[id].parent {
        Some(parent) => parent,
        None => return false,
      }),
      Query::FlatParent => input.flat_parent(id),
      Query::BodyOverflow => input.viewport_overflow(id),
      Query::FlatParentPadding => input.parent_padding(
        match parent(id) {
          Some(parent) => parent,
          None => return false,
        },
        width,
      ),
      Query::StickyParent => input.sticky_parent(width),
      Query::Break => input.starts_line(id),
      Query::UserSelect => input.user_select(id),
      Query::Positioner(fixed) => input.positioner(if fixed {
        Position::Fixed
      } else {
        Position::Absolute
      }),
      Query::Backdrop(node) => input.backdrop(node as usize),
      Query::Scroller(escape) => input.scroller(
        id,
        match dom {
          Some(dom) => &dom.geometry.scroll,
          None => return false,
        },
        escape,
        read.reader != 0,
      ),
      Query::Turned => input.turned(id),
      Query::Rtl(node) => input.rtl(id, node as usize),
      Query::Editable => input.editable(id),
      Query::Uses(node) => match input.svg(node as usize, |_, _| ()) {
        Some(key) => key,
        None => return false,
      },
      Query::Block(node) => input.block(dom, node as usize),
      Query::Scroll(node) => input.scroll(
        node as usize,
        dom.and_then(|dom| dom.geometry.scroll.get(&(node as usize))),
      ),
      Query::Width(node) => input.container_size(dom, node as usize),
      Query::Area(node) => input.grid_area(dom, node as usize),
      Query::Image(node) => input.image(dom, node as usize),
      Query::Look(node) => input.look(node as usize),
      Query::Boxless(node) => input.boxless(node as usize),
      Query::RowFill => input.row_fill(id),
      Query::Collapse => input.collapsed(id),
      Query::Lane => input.lane(id, parent(id)),
      Query::Value(node) => input.value(node as usize),
      Query::Viewport => input.viewport(),
      Query::Theme => input.theme(),
      Query::LineBase(node) => input.line_base(node as usize),
      Query::Definite(node) => input.definite(node as usize, parent(node as usize)),
      Query::Shrinks(node) => input.shrinks(node as usize),
      Query::Spliced(node) => input.spliced(node as usize),
      Query::Room(node) => input.margin_room(node as usize),
    };
    key == read.value
  }
}
