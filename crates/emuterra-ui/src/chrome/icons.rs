use super::*;

/// One clickable rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub hit: Hit,
    pub band: Band,
}

/// One row of the **tunnels panel**: what it says and where it is drawn.
///
/// The row is **one** struct and not four bands in four lists, because the four
/// parts belong together: the text, the sparkline and the action are one row of
/// one tunnel, and a list of texts beside a list of sparklines is a list that
/// can disagree with itself.
#[derive(Debug, Clone, PartialEq)]
pub struct TunnelRowSpot {
    /// The row's own target — the text.
    pub text: Spot,
    /// The row's action — *Start* or *Stop*.
    pub action: Spot,
    /// Where the row's sparkline is drawn.
    pub sparkline: Band,
    /// The tunnel the row is about.
    pub view: emuterra_tunnels::TunnelView,
    /// The traffic the sparkline is drawn from — the metrics ring's buckets.
    ///
    /// Empty when nobody has measured the tunnel's traffic, and the sparkline
    /// then draws **nothing**: there is no shape to draw.
    pub traffic: Vec<u64>,
}
