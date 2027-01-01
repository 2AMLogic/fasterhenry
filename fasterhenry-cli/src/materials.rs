//! Conductivity as a model, not only a number per segment (issue #295).
//!
//! A segment's `sigma` is the bulk conductivity at one temperature. Two
//! effects change the conductivity a real interconnect is solved with, and
//! both are opt-in through the `conductivity` section of a [`Problem`]:
//!
//! * **Temperature.** The volume resistivity rises approximately linearly
//!   near room temperature, `ρ(T) = ρ(Tref) · [1 + α (T − Tref)]`, with α
//!   supplied by the user.
//! * **Size.** In conductors whose width or thickness is comparable to the
//!   electron mean free path, surface and grain-boundary scattering raise the
//!   resistivity above bulk. Copper wires follow Chawla et al., Eq. (6);
//!   ruthenium and cobalt films follow the diffuse-surface Fuchs–Sondheimer
//!   film expression.
//!
//! The segment's own σ in S/m is the bulk reference; the material only
//! selects the scattering parameters. Every parameter below was read from the
//! cited publication. Aluminum and tungsten carry none: no publication with
//! their mean free path or scattering parameters has been read, so they can
//! be assigned for the temperature rule — which needs only the segment's σ
//! and the user's α — and a run that asks for their size effect is refused
//! rather than solved with another metal's parameters.
//!
//! The sources:
//!
//! * J. S. Chawla, F. Gstrein, K. P. O'Brien, J. S. Clarke and D. Gall,
//!   "Electron scattering at surfaces and grain boundaries in Cu thin films
//!   and wires", Phys. Rev. B 84, 235423 (2011), accepted manuscript:
//!   <https://doi.org/10.1103/PhysRevB.84.235423> — λ = 39 nm for bulk Cu at
//!   room temperature, ρo = 1.71 µΩ·cm, Eqs. (1), (5) and (6), the §4.4 wire
//!   fit (p = 0, R = 0.30, D = 115 nm for the small-grain wires) and Table 1.
//! * E. Milosevic, S. Kerdsongpanya and D. Gall, "The Resistivity Size Effect
//!   in Epitaxial Ru(0001) and Co(0001) Layers", IEEE Nanotechnology Symposium
//!   2018, pp. 1–5: <https://par.nsf.gov/biblio/10089436> — λ = 6.7 ± 0.3 nm
//!   (Ru) and 19.5 ± 1.0 nm (Co) for the basal plane with p = 0, and the
//!   cited bulk resistivities 7.6 (Ru) and 5.6 (Co) µΩ·cm.
//! * NBS Circular 31, "Copper Wire Tables" (4th edition), §§1.1–1.2 and
//!   appendix 2: <https://nvlpubs.nist.gov/nistpubs/Legacy/circ/nbscircular31e4.pdf>
//!   — the volume-resistivity law `ρ(T) = ρ20 [1 + (α20 + γ)(T − 20 °C)]`,
//!   and for standard annealed copper 1.7241 µΩ·cm and 0.003 947 /K at 20 °C,
//!   which give 1.5880 µΩ·cm at 0 °C (the temperatures the tests check).
//!
//! The CLI uses [`apply_conductivity`] to resolve the geometry and its report
//! together before solver selection. Library solves use the same calculation
//! when given a problem that still declares a model.

use std::borrow::Cow;

use fasterhenry::geometry::{Geometry, Segment, SegmentDef};
use serde::{Deserialize, Serialize};

use crate::problem::Problem;

/// The opt-in conductivity model of a [`Problem`]: the `conductivity` section
/// of a JSON problem document.
///
/// Each assigned segment uses its bulk resistivity at the run temperature.
/// Enabling [`size_effects`](Self::size_effects) adds the material's scattering
/// contribution to that resistivity, lowering the effective conductivity.
/// A deck always solves with the declared σ.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conductivity {
    /// The temperature the run solves at, in kelvin: a positive finite
    /// number.
    pub temperature_k: f64,
    /// The temperature each segment's `sigma` is stated at, in kelvin: a
    /// positive finite number.
    pub reference_temperature_k: f64,
    /// Whether to add each assigned material's size effect. Off by default,
    /// so a document that only retargets the temperature states nothing here.
    #[serde(default)]
    pub size_effects: bool,
    /// One entry per segment, in segment order: an [`Assignment`], or `null`
    /// to leave that segment's σ exactly as declared.
    pub segments: Vec<Option<Assignment>>,
}

/// One segment's assignment: its metal, which selects the sourced scattering
/// parameters when there are any, and how its resistivity follows
/// temperature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    /// The metal. It selects the scattering parameters of a size effect and
    /// is echoed with the result; the temperature rule does not read it.
    pub material: Material,
    /// The volume-resistivity coefficient α in K⁻¹ of the segment's metal:
    /// `ρ(T) = ρ(Tref) · [1 + α (T − Tref)]`. Required whenever the run
    /// temperature differs from the reference temperature.
    #[serde(default)]
    pub alpha_per_k: Option<f64>,
}

/// The metal of an assigned segment. The JSON spelling is the lower-case
/// symbol: `cu`, `ru`, `co`, `al`, `w`.
///
/// Copper, ruthenium and cobalt carry scattering parameters read from a
/// publication. Aluminum and tungsten carry none, so they follow the
/// temperature rule only: [`mean_free_path_m`](Self::mean_free_path_m) is
/// `None` for them, and a model with size effects refuses their segments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    /// Copper. With size effects, a polycrystalline rectangular wire after
    /// Chawla et al. (2011), Eq. (6).
    Cu,
    /// Ruthenium. With size effects, a wide (0001) film after the diffuse
    /// Fuchs–Sondheimer expression.
    Ru,
    /// Cobalt. With size effects, a wide (0001) film after the diffuse
    /// Fuchs–Sondheimer expression.
    Co,
    /// Aluminum. Temperature only: no sourced scattering parameters, so no
    /// size effect.
    Al,
    /// Tungsten. Temperature only: no sourced scattering parameters, so no
    /// size effect.
    W,
}

/// The surface specularity p of [`Material::Cu`] in Chawla et al. (2011):
/// "p = 0 at Cu-air and Cu-Ta interfaces".
const COPPER_SPECULARITY: f64 = 0.0;

/// The grain-boundary reflection coefficient R fitted to the small-grain Cu
/// wires with Eq. (6) (§4.4: R = 0.30 ± 0.05). A property of that sample,
/// not of copper in general.
const COPPER_GRAIN_REFLECTION: f64 = 0.30;

/// The average in-plane grain size D the §4.4 fit fixed for the small-grain
/// Cu wires. A property of that sample, not of copper in general.
const COPPER_GRAIN_SIZE_M: f64 = 115e-9;

/// The specularity of the Ru(0001) and Co(0001) films in Milosevic et al.:
/// the fits assume completely diffuse scattering at both surfaces, p = 0.
const FILM_SPECULARITY: f64 = 0.0;

/// Euler's constant, to f64 precision, for the E1 power series.
const EULER_MASCHERONI: f64 = 0.577_215_664_901_533;

/// Which expression set a segment's size effect; the `model` of the echo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeModel {
    /// Chawla et al. (2011) Eq. (6): the rectangular-wire surface term of
    /// Eq. (5) plus the grain-boundary term with its `D/w` correction.
    ChawlaEq6Wire,
    /// The diffuse-surface Fuchs–Sondheimer film expression: Chawla et al.
    /// (2011) Eq. (1) at p1 = p2 = 0.
    DiffuseFilm,
    /// No size effect: the bulk conductivity, temperature-scaled.
    Bulk,
}

impl SizeModel {
    /// What the expression assumes about the segment; echoed with each
    /// modeled segment.
    fn assumptions(self) -> &'static str {
        match self {
            Self::ChawlaEq6Wire => {
                "Chawla et al. (2011) Eq. (6): Dingle's rectangular-wire surface term \
                 (Eq. (5), for width and height above the mean free path) plus the \
                 Mayadas-Shatzkes grain term with its D/w correction; the grain \
                 reflection R and grain size D are that paper's small-grain wire \
                 sample, not copper in general"
            }
            Self::DiffuseFilm => {
                "diffuse-surface Fuchs-Sondheimer film expression (Chawla et al. (2011) \
                 Eq. (1), p1 = p2 = 0) for transport in the (0001) basal plane. The \
                 wide-film approximation uses the segment height as the film thickness \
                 and neglects sidewall and grain-boundary scattering"
            }
            Self::Bulk => "no size effect: the bulk conductivity, temperature-scaled",
        }
    }
}

/// What the conductivity model did to one segment — the per-segment echo of
/// the result JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SegmentConductivity {
    /// Index of the segment in `geometry.segments`.
    pub segment: usize,
    /// The assigned metal.
    pub material: Material,
    /// The expression that set the size effect, and with it the assumptions.
    pub model: SizeModel,
    /// What [`model`](Self::model) assumes about the segment.
    pub assumptions: &'static str,
    /// The segment's declared σ in S/m: the bulk reference conductivity.
    pub reference_sigma_s_per_m: f64,
    /// The volume-resistivity coefficient α in K⁻¹, when one was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha_per_k: Option<f64>,
    /// Width of the conducting cross-section, in metres.
    pub width_m: f64,
    /// Height of the conducting cross-section, in metres.
    pub height_m: f64,
    /// The bulk electron mean free path at room temperature, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean_free_path_m: Option<f64>,
    /// The surface specularity p that was applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specularity: Option<f64>,
    /// The grain-boundary reflection coefficient R that was applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grain_reflection: Option<f64>,
    /// The average grain size D that was applied, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grain_size_m: Option<f64>,
    /// `ρbulk(T) / ρbulk(Tref) = 1 + α (T − Tref)`.
    pub temperature_ratio: f64,
    /// `ρsize(Tref) / ρbulk(Tref)`; exactly 1 without size effects.
    pub size_resistivity_ratio: f64,
    /// The bulk resistivity at the run temperature, in Ω·m.
    pub bulk_resistivity_ohm_m: f64,
    /// The reference-temperature size excess `ρsize(Tref) − ρbulk(Tref)` that
    /// was added to it unchanged, in Ω·m; 0 without size effects.
    pub size_excess_ohm_m: f64,
    /// Their sum: the resistivity the segment was solved with, in Ω·m.
    pub effective_resistivity_ohm_m: f64,
    /// Its reciprocal: the σ in S/m the segment was solved with.
    pub effective_sigma_s_per_m: f64,
}

/// The conductivity model of a run, resolved: what
/// [`effective_conductivity`] applied, echoed as the result's `conductivity`
/// object.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConductivityReport {
    /// The temperature the run solved at, in kelvin.
    pub temperature_k: f64,
    /// The temperature the declared σ values are stated at, in kelvin.
    pub reference_temperature_k: f64,
    /// Whether size effects were added.
    pub size_effects: bool,
    /// How the two temperatures were joined, stated once for every segment.
    pub temperature_model: &'static str,
    /// The assigned segments, in segment order. A `null` assignment leaves
    /// its segment's σ as declared and is not listed.
    pub segments: Vec<SegmentConductivity>,
}

impl Material {
    /// The bulk electron mean free path at room temperature, in metres:
    /// `None` for a metal whose scattering parameters have not been read from
    /// a publication.
    pub fn mean_free_path_m(self) -> Option<f64> {
        match self {
            Self::Cu => Some(39e-9),
            Self::Ru => Some(6.7e-9),
            Self::Co => Some(19.5e-9),
            Self::Al | Self::W => None,
        }
    }

    /// The bulk resistivity at room temperature in Ω·m, as published for the
    /// material the parameters were measured on: 1.71 µΩ·cm for Cu (Chawla
    /// et al., §4.3) and 7.6 (Ru) and 5.6 (Co) µΩ·cm for the basal plane
    /// (Milosevic et al.). `None` for a metal with no sourced parameters.
    ///
    /// A reference for documentation and fixtures only. The solve never
    /// reads it: a segment's own σ is its bulk reference, even when it names
    /// a material.
    pub fn published_bulk_resistivity_ohm_m(self) -> Option<f64> {
        match self {
            Self::Cu => Some(1.71e-8),
            Self::Ru => Some(7.6e-8),
            Self::Co => Some(5.6e-8),
            Self::Al | Self::W => None,
        }
    }

    /// The metal's name, for messages.
    fn metal(self) -> &'static str {
        match self {
            Self::Cu => "copper",
            Self::Ru => "ruthenium",
            Self::Co => "cobalt",
            Self::Al => "aluminum",
            Self::W => "tungsten",
        }
    }
}

/// The conductivity model of `problem` as the solve applies it: `None` when
/// the problem declares none, otherwise one entry per assigned segment with
/// the effective σ it was solved with and every input that produced it.
///
/// [`run_reporting_with`](crate::run_reporting_with) and
/// [`run_with_currents`](crate::run_with_currents) resolve the same values
/// through the same function, so a caller that echoes this reports what was
/// solved. Rejects the model the solve would reject: a nonphysical
/// temperature, a temperature change without a coefficient, a mismatched
/// assignment count, a size effect for a metal without sourced scattering
/// parameters, a copper wire outside its expression's domain, or a
/// nonpositive effective resistivity.
pub fn effective_conductivity(problem: &Problem) -> Result<Option<ConductivityReport>, String> {
    effective_geometry(problem).map(|(_, report)| report)
}

/// Resolve the model into the segment conductivities and return its report.
/// On success, the problem holds the effective geometry and its conductivity
/// model is cleared. Solver selection and assembly then use those σ values directly.
pub fn apply_conductivity(problem: &mut Problem) -> Result<Option<ConductivityReport>, String> {
    let (geometry, report) = effective_geometry(problem)?;
    if let Cow::Owned(geometry) = geometry {
        problem.geometry = geometry;
    }
    problem.conductivity = None;
    Ok(report)
}

/// The geometry the solve assembles and the echo of how it got there.
///
/// The geometry is borrowed — the problem's own, bit for bit — unless a
/// segment's effective σ differs from its declared one, so an unmodeled or
/// identity model leaves the assembly input exactly as it was.
pub(crate) fn effective_geometry(
    problem: &Problem,
) -> Result<(Cow<'_, Geometry>, Option<ConductivityReport>), String> {
    let Some(model) = &problem.conductivity else {
        return Ok((Cow::Borrowed(&problem.geometry), None));
    };
    check_temperature(model.temperature_k, "temperature_k")?;
    check_temperature(model.reference_temperature_k, "reference_temperature_k")?;

    let definitions = problem.geometry.segment_defs();
    if model.segments.len() != definitions.len() {
        return Err(format!(
            "conductivity: {} segment assignments, but the geometry has {} segment{}",
            model.segments.len(),
            definitions.len(),
            if definitions.len() == 1 { "" } else { "s" },
        ));
    }

    let mut resolved = Vec::new();
    for (index, assignment) in model.segments.iter().enumerate() {
        let Some(assignment) = assignment else {
            continue;
        };
        let segment = problem
            .geometry
            .segment(index)
            .ok_or_else(|| format!("conductivity: segment {index} is not in the geometry"))?;
        resolved.push(resolve_segment(index, &segment, assignment, model)?);
    }

    let changed = resolved.iter().any(|entry| {
        entry.effective_sigma_s_per_m.to_bits() != entry.reference_sigma_s_per_m.to_bits()
    });
    let geometry = if !changed {
        Cow::Borrowed(&problem.geometry)
    } else {
        let mut next = resolved.iter().peekable();
        let definitions = definitions
            .iter()
            .enumerate()
            .map(|(index, definition)| match next.peek() {
                Some(entry) if entry.segment == index => {
                    let entry = next.next().expect("peeked");
                    SegmentDef {
                        sigma: entry.effective_sigma_s_per_m,
                        ..*definition
                    }
                }
                _ => *definition,
            })
            .collect();
        let geometry = Geometry::from_parts_with_ties(
            problem.geometry.nodes().to_vec(),
            definitions,
            problem.geometry.ties().to_vec(),
        )
        .map_err(|error| format!("conductivity: effective geometry is invalid: {error}"))?;
        Cow::Owned(geometry)
    };

    let report = ConductivityReport {
        temperature_k: model.temperature_k,
        reference_temperature_k: model.reference_temperature_k,
        size_effects: model.size_effects,
        temperature_model: TEMPERATURE_MODEL,
        segments: resolved,
    };
    Ok((geometry, Some(report)))
}

/// The temperature rule every segment follows, echoed once per run.
const TEMPERATURE_MODEL: &str = "rho(T) = (1/sigma) * [1 + alpha_per_k * (temperature_k - \
     reference_temperature_k)]; with size_effects, the reference-temperature excess \
     rho_size(Tref) - rho_bulk(Tref) is added once, unchanged: a fixed-excess approximation \
     that holds near room temperature";

fn check_temperature(value: f64, field: &str) -> Result<(), String> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(format!(
            "conductivity: {field} must be a positive finite number of kelvin, got {value}"
        ))
    }
}

/// The effective conductivity of one assigned segment, with its echo.
fn resolve_segment(
    index: usize,
    segment: &Segment,
    assignment: &Assignment,
    model: &Conductivity,
) -> Result<SegmentConductivity, String> {
    let material = assignment.material;
    let name = format!("conductivity: segment {index} ({material:?})");

    let alpha = match assignment.alpha_per_k {
        Some(alpha) if !alpha.is_finite() => {
            return Err(format!(
                "{name}: alpha_per_k must be a finite number, got {alpha}"
            ));
        }
        Some(alpha) => Some(alpha),
        None if model.temperature_k == model.reference_temperature_k => None,
        None => {
            return Err(format!(
                "{name}: the run temperature {} K differs from the reference {} K, so \
                 alpha_per_k (the volume-resistivity coefficient in 1/K) is required",
                model.temperature_k, model.reference_temperature_k
            ));
        }
    };
    let temperature_ratio =
        1.0 + alpha.unwrap_or(0.0) * (model.temperature_k - model.reference_temperature_k);

    let lambda = material.mean_free_path_m();
    let (size_model, size_ratio, scattering) = match (model.size_effects, lambda) {
        (false, _) => (SizeModel::Bulk, 1.0, None),
        // Refused, never solved with another metal's parameters.
        (true, None) => {
            return Err(format!(
                "{name}: size_effects needs an electron mean free path and scattering \
                 parameters, and none has been read from a publication for {}; with \
                 size_effects off its sigma is still scaled with temperature",
                material.metal()
            ));
        }
        (true, Some(lambda)) if material == Material::Cu => {
            // Chawla et al., section 3: Eq. (5) is "valid when ... both the
            // wire width w and height d are larger than lambda".
            if segment.width <= lambda || segment.height <= lambda {
                return Err(format!(
                    "{name}: {:.1} nm wide by {:.1} nm high, but the rectangular-wire \
                     expression needs the width and the height above the {:.1} nm mean free \
                     path",
                    segment.width * 1e9,
                    segment.height * 1e9,
                    lambda * 1e9
                ));
            }
            let ratio = wire_resistivity_ratio(
                segment.width,
                segment.height,
                lambda,
                COPPER_SPECULARITY,
                COPPER_GRAIN_REFLECTION,
                COPPER_GRAIN_SIZE_M,
            );
            (
                SizeModel::ChawlaEq6Wire,
                ratio,
                Some(Scattering {
                    mean_free_path_m: lambda,
                    specularity: COPPER_SPECULARITY,
                    grain_reflection: Some(COPPER_GRAIN_REFLECTION),
                    grain_size_m: Some(COPPER_GRAIN_SIZE_M),
                }),
            )
        }
        (true, Some(lambda)) => (
            SizeModel::DiffuseFilm,
            1.0 / film_conductivity_ratio(segment.height / lambda),
            Some(Scattering {
                mean_free_path_m: lambda,
                specularity: FILM_SPECULARITY,
                grain_reflection: None,
                grain_size_m: None,
            }),
        ),
    };

    let reference = segment.sigma;
    let rho_ref = 1.0 / reference;
    let bulk = rho_ref * temperature_ratio;
    let excess = rho_ref * (size_ratio - 1.0);
    let rho_eff = bulk + excess;
    if !(rho_eff.is_finite() && rho_eff > 0.0) {
        return Err(format!(
            "{name}: the effective resistivity at {} K is not a positive finite number \
             ({} ohm m)",
            model.temperature_k, rho_eff
        ));
    }
    // The identity path passes the declared sigma through untouched: the
    // reciprocal of a reciprocal is not always the same float.
    let identity = !model.size_effects && model.temperature_k == model.reference_temperature_k;
    let effective = if identity { reference } else { 1.0 / rho_eff };
    if !(effective.is_finite() && effective > 0.0) {
        return Err(format!(
            "{name}: the effective conductivity at {} K is not a positive finite number \
             ({} S/m)",
            model.temperature_k, effective
        ));
    }

    Ok(SegmentConductivity {
        segment: index,
        material,
        model: size_model,
        assumptions: size_model.assumptions(),
        reference_sigma_s_per_m: reference,
        alpha_per_k: alpha,
        width_m: segment.width,
        height_m: segment.height,
        mean_free_path_m: scattering.as_ref().map(|applied| applied.mean_free_path_m),
        specularity: scattering.as_ref().map(|applied| applied.specularity),
        grain_reflection: scattering
            .as_ref()
            .and_then(|applied| applied.grain_reflection),
        grain_size_m: scattering.as_ref().and_then(|applied| applied.grain_size_m),
        temperature_ratio,
        size_resistivity_ratio: size_ratio,
        bulk_resistivity_ohm_m: bulk,
        size_excess_ohm_m: excess,
        effective_resistivity_ohm_m: rho_eff,
        effective_sigma_s_per_m: effective,
    })
}

/// The scattering inputs a size-effect expression applied to a segment.
struct Scattering {
    mean_free_path_m: f64,
    specularity: f64,
    grain_reflection: Option<f64>,
    grain_size_m: Option<f64>,
}

/// `ρ/ρo` of a rectangular polycrystalline wire of `width_m` by `height_m`:
/// Chawla et al. (2011) Eq. (6),
///
/// `1 + (3/8)(1 − p) λ (1/width + 1/height) + (3/2) α (1 + D/width)`,
///
/// with `α = (λ/D) R/(1 − R)` from Eq. (2): the Dingle surface term of
/// Eq. (5), valid when width and height both exceed λ, plus the Mayadas–
/// Shatzkes grain term and its semi-empirical `D/w` correction for narrow
/// wires.
fn wire_resistivity_ratio(
    width_m: f64,
    height_m: f64,
    mean_free_path_m: f64,
    specularity: f64,
    grain_reflection: f64,
    grain_size_m: f64,
) -> f64 {
    let alpha = (mean_free_path_m / grain_size_m) * grain_reflection / (1.0 - grain_reflection);
    1.0 + 0.375 * (1.0 - specularity) * mean_free_path_m * (1.0 / width_m + 1.0 / height_m)
        + 1.5 * alpha * (1.0 + grain_size_m / width_m)
}

/// `σ/σo` of a film of `thickness_m` with completely diffuse surfaces, for
/// `kappa = thickness/λ`: Chawla et al. (2011) Eq. (1) at p1 = p2 = 0,
///
/// `1 − (3/(2κ)) ∫₁^∞ (1/t³ − 1/t⁵)(1 − e^(−κt)) dt`.
///
/// The integral is evaluated in closed form with the exponential integral
/// `E1`, so no quadrature runs per segment. Its limits are `3/(8κ)` for the
/// relative resistivity excess of a thick film and `(3/4) κ ln(1/κ)` for the
/// conductivity ratio of a thin one.
fn film_conductivity_ratio(kappa: f64) -> f64 {
    if kappa <= 1e-3 {
        // Subtracting the integral term from 1 loses precision for thin films.
        // Expanding the ratio itself with L = γ + ln κ gives
        // 3κ(1−L)/4 + κ²/2 + κ³(L/16−31/192) − κ⁴/120.
        // The first omitted term, κ⁵/1920, is below one ulp at the cutoff.
        let log_term = EULER_MASCHERONI + kappa.ln();
        return kappa
            * (0.75 * (1.0 - log_term)
                + kappa * (0.5 + kappa * (log_term / 16.0 - 31.0 / 192.0 - kappa / 120.0)));
    }
    // The integral in closed form, with E1 the exponential integral:
    // (1 - e^-k)/4 + k e^-k (10 + k - k^2)/24 - (k^2/2 - k^4/24) E1(k).
    let e = (-kappa).exp();
    let integral = -(-kappa).exp_m1() / 4.0 + kappa * e * (10.0 + kappa - kappa * kappa) / 24.0
        - (kappa * kappa / 2.0 - kappa.powi(4) / 24.0) * exp1(kappa);
    1.0 - 1.5 / kappa * integral
}

/// The exponential integral `E1(x) = ∫ₓ^∞ e^(−t)/t dt` for `x > 0`: a power
/// series below 1 and a continued fraction above, the split Numerical
/// Recipes' `expint` uses. Agrees with quadrature to 1e-12 relative.
fn exp1(x: f64) -> f64 {
    if x < 1.0 {
        // E1(x) = -gamma - ln x - sum_{k>=1} (-x)^k / (k k!).
        let mut sum = 0.0;
        let mut term = 1.0;
        for k in 1.. {
            term *= -x / k as f64;
            let contribution = term / k as f64;
            sum += contribution;
            if contribution.abs() <= f64::EPSILON * sum.abs() {
                break;
            }
        }
        -EULER_MASCHERONI - x.ln() - sum
    } else {
        // Modified Lentz evaluation of the continued fraction
        // E1(x) = e^-x / (x + 1 - 1^2 / (x + 3 - 2^2 / (x + 5 - ...))).
        let tiny = 1e-300;
        let mut b = x + 1.0;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut fraction = d;
        for i in 1..=300 {
            let a = -i * i;
            b += 2.0;
            d = a as f64 * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + a as f64 / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = c * d;
            fraction *= delta;
            if (delta - 1.0).abs() <= f64::EPSILON {
                break;
            }
        }
        (-x).exp() * fraction
    }
}

#[cfg(test)]
mod tests {
    use fasterhenry::geometry::{Node, NodeId};
    use fasterhenry::mesh::Port;
    use fasterhenry::solve::{Discretization, Subdivision};

    use super::*;

    const NM: f64 = 1e-9;

    fn relative_error(actual: f64, expected: f64) -> f64 {
        (actual - expected).abs() / expected
    }

    /// A one-segment problem of `width` × `height` metres and bulk σ `sigma`
    /// that declares the conductivity model `model`.
    fn modeled(width: f64, height: f64, sigma: f64, model: Conductivity) -> Problem {
        Problem {
            planes: vec![],
            plane_connections: vec![],
            geometry: Geometry::from_parts(
                vec![Node::new(0.0, 0.0, 0.0), Node::new(1e-5, 0.0, 0.0)],
                vec![SegmentDef::new(NodeId(0), NodeId(1), width, height, sigma)],
            )
            .unwrap(),
            ports: vec![Port::new(NodeId(0), NodeId(1))],
            discretization: Discretization::Uniform(Subdivision::new(2, 2)),
            coupling: fasterhenry::Coupling::all_pairs(),
            conductivity: Some(model),
            frequencies_hz: vec![0.0],
        }
    }

    fn assignment(material: Material, alpha_per_k: Option<f64>) -> Conductivity {
        Conductivity {
            temperature_k: 293.15,
            reference_temperature_k: 293.15,
            size_effects: false,
            segments: vec![Some(Assignment {
                material,
                alpha_per_k,
            })],
        }
    }

    /// The resistivity in µΩ·cm the one assigned segment was solved with.
    fn solved_microhm_cm(problem: &Problem) -> f64 {
        let report = effective_conductivity(problem).unwrap().unwrap();
        report.segments[0].effective_resistivity_ohm_m * 1e8
    }

    /// Chawla et al., §4.4 and Fig. 5: 45-nm-thick small-grain Cu wires at
    /// 298 K, with ρref = 1.71 µΩ·cm. Eq. (6) with the fitted parameters
    /// (λ = 39 nm, p = 0, R = 0.30, D = 115 nm) gives 3.637 and 2.838 µΩ·cm
    /// at 68 and 340 nm width; the wires measured 3.62 and 2.95 µΩ·cm. The
    /// 5 % is the regression allowance of that fit (0.5 % and 3.8 % here).
    #[test]
    fn copper_wire_preset_matches_the_measured_small_grain_wires() {
        let modelled = |width_nm: f64| {
            1.71 * wire_resistivity_ratio(
                width_nm * NM,
                45.0 * NM,
                39.0 * NM,
                COPPER_SPECULARITY,
                COPPER_GRAIN_REFLECTION,
                COPPER_GRAIN_SIZE_M,
            )
        };
        assert!(relative_error(modelled(68.0), 3.637) < 2e-4);
        assert!(relative_error(modelled(340.0), 2.838) < 2e-4);
        for (width_nm, measured) in [(68.0, 3.62), (340.0, 2.95)] {
            let error = relative_error(modelled(width_nm), measured);
            assert!(error <= 0.05, "{width_nm} nm: {error:.4}");
        }

        // The preset through the model: the same two resistivities, from the
        // segment's own sigma rather than a published bulk value.
        for width_nm in [68.0, 340.0] {
            let mut model = assignment(Material::Cu, None);
            model.size_effects = true;
            let sigma = 1.0 / 1.71e-8;
            let problem = modeled(width_nm * NM, 45.0 * NM, sigma, model);
            let error = relative_error(solved_microhm_cm(&problem), modelled(width_nm));
            assert!(error < 1e-12, "{width_nm} nm: {error:.2e}");
        }
    }

    /// Eq. (6) tends to bulk — `ρ/ρo → 1` — as the wire's width, thickness
    /// and grain size grow: each term is inversely proportional to a length.
    #[test]
    fn copper_wire_approaches_bulk_as_its_dimensions_and_grain_size_grow() {
        let excess = |width_m: f64, height_m: f64, grain_size_m: f64| {
            wire_resistivity_ratio(
                width_m,
                height_m,
                Material::Cu.mean_free_path_m().unwrap(),
                COPPER_SPECULARITY,
                COPPER_GRAIN_REFLECTION,
                grain_size_m,
            ) - 1.0
        };
        // Growing any one of the three lowers the excess.
        let (w, h, d) = (1e-6, 1e-6, 1e-6);
        let base = excess(w, h, d);
        assert!(excess(10.0 * w, h, d) < base);
        assert!(excess(w, 10.0 * h, d) < base);
        assert!(excess(w, h, 10.0 * d) < base);

        // Growing all three together divides it by the scale — to the
        // round-off of subtracting 1 from a ratio near it — down to a
        // 1 mm wire with 1 mm grains: 0.079 → 7.9e-5.
        let mut previous = base;
        for scale in [10.0_f64, 100.0, 1000.0] {
            let grown = excess(scale * w, scale * h, scale * d);
            assert!(
                relative_error(grown * scale, previous) < 1e-10,
                "scale {scale}: {} vs {previous:e}",
                grown * scale
            );
            previous = grown * scale;
        }
        assert!(relative_error(previous, 0.0794) < 1e-3, "{previous:e}");
        assert!(excess(1000.0 * w, 1000.0 * h, 1000.0 * d) < 1e-4);
    }

    /// The preset is a sample: R and D are fixed, and the grain term is
    /// `(3/2) α (1 + D/w)` with `α = (λ/D) R/(1 − R)`, not `(3/2) α` alone.
    #[test]
    fn copper_wire_grain_term_carries_its_linewidth_correction() {
        let (w, h, lam) = (100.0 * NM, 45.0 * NM, 39.0 * NM);
        let alpha =
            (lam / COPPER_GRAIN_SIZE_M) * COPPER_GRAIN_REFLECTION / (1.0 - COPPER_GRAIN_REFLECTION);
        let surface = 0.375 * lam * (1.0 / w + 1.0 / h);
        let expected = 1.0 + surface + 1.5 * alpha * (1.0 + COPPER_GRAIN_SIZE_M / w);
        let actual =
            wire_resistivity_ratio(w, h, lam, 0.0, COPPER_GRAIN_REFLECTION, COPPER_GRAIN_SIZE_M);
        assert!(relative_error(actual, expected) < 1e-12);
        assert!(actual > 1.0 + surface + 1.5 * alpha);
    }

    /// Chawla et al., Table 1, single-crystal rows: Eq. (1) at p1 = p2 = 0
    /// with ρo = 1.71 µΩ·cm and λ = 39 nm gives 2.48, 2.76 and 3.23 µΩ·cm at
    /// 40, 30 and 20 nm. The table is printed to two decimals and is not
    /// reproduced digit for digit (2.480, 2.741, 3.240), so 1 % is the bound.
    #[test]
    fn diffuse_film_reproduces_the_published_single_crystal_layers() {
        for (thickness_nm, published) in [(40.0, 2.48), (30.0, 2.76), (20.0, 3.23)] {
            let rho = 1.71 / film_conductivity_ratio(thickness_nm / 39.0);
            let error = relative_error(rho, published);
            assert!(error < 0.01, "{thickness_nm} nm: {rho:.3} vs {published}");
        }
    }

    /// A thick diffuse film: the relative resistivity excess tends to
    /// `3/(8κ)`, from above.
    #[test]
    fn diffuse_film_excess_approaches_three_eighths_over_kappa() {
        let mut previous = f64::INFINITY;
        for kappa in [10.0_f64, 100.0, 1000.0, 10_000.0] {
            let excess = 1.0 / film_conductivity_ratio(kappa) - 1.0;
            let error = relative_error(excess, 3.0 / (8.0 * kappa));
            assert!((0.0..0.05).contains(&error), "kappa {kappa}: {error:.5}");
            assert!(
                error < previous,
                "kappa {kappa}: {error:.5} vs {previous:.5}"
            );
            previous = error;
        }
    }

    /// A thin diffuse film: `σ/σo` tends to `(3/4) κ ln(1/κ)` to leading
    /// order. The next term is O(κ), so the ratio closes on 1 only
    /// logarithmically — 1.09 at κ = 1e-2, 1.03 at κ = 1e-6.
    #[test]
    fn diffuse_film_conductivity_approaches_the_thin_film_logarithm() {
        let mut previous = f64::INFINITY;
        for kappa in [1e-2_f64, 1e-4, 1e-6, 1e-8, 1e-9, 1e-10, 1e-12] {
            let leading = 0.75 * kappa * (1.0 / kappa).ln();
            let ratio = film_conductivity_ratio(kappa) / leading;
            assert!((1.0..1.1).contains(&ratio), "kappa {kappa}: {ratio:.5}");
            assert!(
                ratio < previous,
                "kappa {kappa}: {ratio:.5} vs {previous:.5}"
            );
            previous = ratio;
        }
        assert!(previous < 1.016, "{previous:.5}");

        for kappa in [1e-8_f64, 1e-4, 1.0, 100.0, 1e6] {
            let ratio = film_conductivity_ratio(kappa);
            assert!((0.0..1.0).contains(&ratio), "kappa {kappa}: {ratio}");
        }
    }

    #[test]
    fn diffuse_film_agrees_with_high_precision_ratios() {
        // The closed form evaluated with 90-digit arithmetic, including
        // points on either side of the small-κ expansion's cutoff.
        for (kappa, expected) in [
            (1e-12, 2.104_035_408_827_076e-11),
            (1e-10, 1.758_647_644_882_919_3e-9),
            (1e-9, 1.585_953_762_953_366e-8),
            (0.000_999, 0.005_493_654_875_706_808),
            (0.001_001, 0.005_503_152_682_160_159),
        ] {
            let actual = film_conductivity_ratio(kappa);
            assert!(
                relative_error(actual, expected) < 1e-12,
                "κ={kappa}: {actual}"
            );
        }
    }

    #[test]
    fn exp1_agrees_with_published_values() {
        // Reference values, cross-checked against quadrature of the defining integral.
        assert!(relative_error(exp1(1.0), 0.219_383_934_395_520) < 1e-14);
        assert!(relative_error(exp1(0.1), 1.822_923_958_419_391) < 1e-14);
        assert!(relative_error(exp1(0.5), 0.559_773_594_776_161) < 1e-14);
        assert!(relative_error(exp1(5.0), 1.148_295_591_275_326e-3) < 1e-12);
        assert!(relative_error(exp1(10.0), 4.156_968_929_685_316e-6) < 1e-10);
        assert!(relative_error(exp1(1e-8), 17.843_465_089_050_83) < 1e-13);
        // Thick films drive the argument far past where e^(−x) is nonzero.
        assert_eq!(exp1(1000.0), 0.0);
    }

    /// NBS Circular 31, §§1.1–1.2 and appendix 2: standard annealed copper
    /// has ρ = 1.7241 µΩ·cm at 20 °C and a volume-resistivity coefficient of
    /// 0.003 947 /°C there (`ρo = ρ20 [1 − 20 (0.003947)] = 1.5880` at 0 °C).
    /// With size effects off the model is that expression, and at the
    /// reference temperature it is the identity, bit for bit.
    #[test]
    fn annealed_copper_follows_the_nbs_volume_resistivity_expression() {
        let mut model = assignment(Material::Cu, Some(0.003_947));
        let sigma = 1.0 / 1.7241e-8;

        model.temperature_k = 293.15;
        let problem = modeled(1e-4, 3.5e-5, sigma, model.clone());
        let report = effective_conductivity(&problem).unwrap().unwrap();
        assert_eq!(
            report.segments[0].effective_sigma_s_per_m.to_bits(),
            sigma.to_bits()
        );
        assert!((report.segments[0].effective_resistivity_ohm_m - 1.7241e-8).abs() < 1e-4 * 1e-8);

        model.temperature_k = 273.15;
        let problem = modeled(1e-4, 3.5e-5, sigma, model);
        let error = (solved_microhm_cm(&problem) - 1.5880).abs();
        assert!(error < 0.0001, "{error:.6}");
    }

    /// With size effects on, the reference-temperature excess is added once:
    /// `ρ(T) = ρref (1 + α ΔT) + ρref (F − 1)`.
    #[test]
    fn size_excess_is_added_once_on_top_of_the_temperature_scaling() {
        let mut model = assignment(Material::Ru, Some(0.004));
        model.size_effects = true;
        model.temperature_k = 373.15;
        let problem = modeled(1e-6, 20.0 * NM, 1.0 / 7.6e-8, model);
        let entry = &effective_conductivity(&problem).unwrap().unwrap().segments[0];
        assert_eq!(entry.model, SizeModel::DiffuseFilm);
        let rho_ref = 7.6e-8;
        let expected_excess = rho_ref * (1.0 / film_conductivity_ratio(20.0 / 6.7) - 1.0);
        assert!(relative_error(entry.size_excess_ohm_m, expected_excess) < 1e-12);
        let expected = rho_ref * (1.0 + 0.004 * 80.0) + expected_excess;
        assert!(relative_error(entry.effective_resistivity_ohm_m, expected) < 1e-12);
        assert!(relative_error(entry.effective_sigma_s_per_m, 1.0 / expected) < 1e-12);
    }

    #[test]
    fn a_null_assignment_and_an_identity_model_keep_the_declared_sigma() {
        let mut model = assignment(Material::Co, None);
        model.segments.push(None);
        // σ deliberately unlike the published 5.6 µΩ·cm.
        let sigma = 5.8e7;
        let mut problem = modeled(1e-6, 5.0 * NM, sigma, model);
        problem.geometry = Geometry::from_parts(
            vec![
                Node::new(0.0, 0.0, 0.0),
                Node::new(1e-5, 0.0, 0.0),
                Node::new(2e-5, 0.0, 0.0),
            ],
            vec![
                SegmentDef::new(NodeId(0), NodeId(1), 1e-6, 5.0 * NM, sigma),
                SegmentDef::new(NodeId(1), NodeId(2), 1e-6, 5.0 * NM, sigma),
            ],
        )
        .unwrap();
        let (geometry, report) = effective_geometry(&problem).unwrap();
        assert!(matches!(geometry, Cow::Borrowed(_)));
        let report = report.unwrap();
        assert_eq!(report.segments.len(), 1);
        assert_eq!(report.segments[0].segment, 0);
        assert_eq!(
            report.segments[0].effective_sigma_s_per_m.to_bits(),
            sigma.to_bits()
        );
        for definition in geometry.segment_defs() {
            assert_eq!(definition.sigma.to_bits(), sigma.to_bits());
        }
    }

    #[test]
    fn unmodeled_problems_have_no_report_and_their_own_geometry() {
        let mut problem = modeled(1e-6, 5.0 * NM, 5.8e7, assignment(Material::Cu, None));
        problem.conductivity = None;
        let (geometry, report) = effective_geometry(&problem).unwrap();
        assert!(report.is_none());
        assert!(matches!(geometry, Cow::Borrowed(_)));
        assert!(std::ptr::eq(geometry.as_ref(), &problem.geometry));
    }

    #[test]
    fn effective_geometry_carries_the_effective_sigma() {
        let mut model = assignment(Material::Co, Some(0.006));
        model.size_effects = true;
        let problem = modeled(1e-6, 5.0 * NM, 5.8e7, model);
        let (geometry, report) = effective_geometry(&problem).unwrap();
        let geometry = geometry.as_ref();
        assert!(!std::ptr::eq(geometry, &problem.geometry));
        let effective = report.unwrap().segments[0].effective_sigma_s_per_m;
        assert_eq!(
            geometry.segment_defs()[0].sigma.to_bits(),
            effective.to_bits()
        );
        assert_eq!(geometry.nodes().len(), problem.geometry.nodes().len());
        assert!(effective < 5.8e7);
    }

    /// The rebuilt geometry keeps the ties. The loop basis is grown from it,
    /// so a tie dropped here would quietly disconnect what the deck joined.
    #[test]
    fn effective_geometry_keeps_the_ties() {
        let mut model = assignment(Material::Co, Some(0.006));
        model.size_effects = true;
        model.segments.push(None);
        let mut problem = modeled(1e-6, 5.0 * NM, 5.8e7, model);
        problem.geometry = Geometry::from_parts_with_ties(
            vec![
                Node::new(0.0, 0.0, 0.0),
                Node::new(1e-5, 0.0, 0.0),
                Node::new(2e-5, 0.0, 0.0),
                Node::new(3e-5, 0.0, 0.0),
            ],
            vec![
                SegmentDef::new(NodeId(0), NodeId(1), 1e-6, 5.0 * NM, 5.8e7),
                SegmentDef::new(NodeId(2), NodeId(3), 1e-6, 5.0 * NM, 5.8e7),
            ],
            vec![[NodeId(1), NodeId(2)]],
        )
        .unwrap();
        problem.ports = vec![Port::new(NodeId(0), NodeId(3))];
        let (geometry, _) = effective_geometry(&problem).unwrap();
        assert!(
            !std::ptr::eq(geometry.as_ref(), &problem.geometry),
            "σ changed"
        );
        assert_eq!(geometry.ties(), &[[NodeId(1), NodeId(2)]]);
    }

    #[test]
    fn nonphysical_temperatures_are_rejected() {
        for (temperature_k, reference_temperature_k) in [
            (0.0, 293.15),
            (-273.15, 293.15),
            (f64::NAN, 293.15),
            (f64::INFINITY, 293.15),
            (293.15, 0.0),
            (293.15, f64::NEG_INFINITY),
        ] {
            let mut model = assignment(Material::Cu, Some(0.0039));
            model.temperature_k = temperature_k;
            model.reference_temperature_k = reference_temperature_k;
            let error = effective_conductivity(&modeled(1e-6, 5.0 * NM, 5.8e7, model))
                .expect_err("a nonphysical temperature cannot be modeled");
            let named = if temperature_k.is_finite() && temperature_k > 0.0 {
                "reference_temperature_k"
            } else {
                "temperature_k"
            };
            assert!(error.contains(named), "{error}");
        }
    }

    #[test]
    fn a_temperature_change_needs_a_finite_coefficient() {
        for alpha in [None, Some(f64::NAN), Some(f64::INFINITY)] {
            let mut model = assignment(Material::Ru, alpha);
            model.temperature_k = 358.15;
            let error = effective_conductivity(&modeled(1e-6, 5.0 * NM, 5.8e7, model))
                .expect_err("a temperature change without a coefficient cannot be modeled");
            assert!(error.contains("alpha_per_k"), "{error}");
        }
    }

    #[test]
    fn mismatched_assignment_counts_are_rejected() {
        let mut model = assignment(Material::Cu, None);
        model.segments.push(None);
        let error = effective_conductivity(&modeled(1e-6, 5.0 * NM, 5.8e7, model))
            .expect_err("two assignments for one segment cannot be modeled");
        assert!(error.contains("2"), "{error}");
        assert!(error.contains("1 segment"), "{error}");
    }

    /// Chawla et al., §3: Eq. (5) is "valid when … both the wire width w and
    /// height d are larger than λ".
    #[test]
    fn copper_dimensions_at_or_below_the_mean_free_path_are_rejected() {
        let lambda = Material::Cu.mean_free_path_m().unwrap();
        for (width, height) in [
            (lambda, 45.0 * NM),
            (68.0 * NM, lambda),
            (20.0 * NM, 20.0 * NM),
        ] {
            let mut model = assignment(Material::Cu, None);
            model.size_effects = true;
            let error = effective_conductivity(&modeled(width, height, 5.8e7, model))
                .expect_err("a copper wire outside the expression's domain cannot be modeled");
            assert!(error.contains("mean free path"), "{error}");
        }
        // The film expression has no such bound: 5 nm of Ru or Co models.
        for material in [Material::Ru, Material::Co] {
            let mut model = assignment(material, None);
            model.size_effects = true;
            assert!(
                effective_conductivity(&modeled(1e-6, 5.0 * NM, 5.8e7, model))
                    .unwrap()
                    .is_some()
            );
        }
    }

    #[test]
    fn nonpositive_effective_resistivity_is_rejected() {
        // α ΔT = −2: the linear law has crossed zero.
        let mut model = assignment(Material::Cu, Some(0.01));
        model.temperature_k = 93.15;
        let error = effective_conductivity(&modeled(1e-6, 5.0 * NM, 5.8e7, model))
            .expect_err("a negative resistivity cannot be solved with");
        assert!(error.contains("resistivity"), "{error}");
    }

    #[test]
    fn material_spellings_and_reference_values() {
        for (text, material) in [
            ("\"cu\"", Material::Cu),
            ("\"ru\"", Material::Ru),
            ("\"co\"", Material::Co),
        ] {
            assert_eq!(serde_json::from_str::<Material>(text).unwrap(), material);
            assert_eq!(serde_json::to_string(&material).unwrap(), text);
            assert!(material.mean_free_path_m().unwrap() > 0.0);
            assert!(material.published_bulk_resistivity_ohm_m().unwrap() > 0.0);
        }
        // Gold is not a metal of the model: still an error naming it.
        assert!(serde_json::from_str::<Material>("\"au\"")
            .unwrap_err()
            .to_string()
            .starts_with("unknown variant `au`, expected one of `cu`, `ru`, `co`, `al`, `w`"));
        assert!(relative_error(Material::Cu.mean_free_path_m().unwrap(), 39.0 * NM) < 1e-15);
        assert!(relative_error(Material::Ru.mean_free_path_m().unwrap(), 6.7 * NM) < 1e-15);
        assert!(relative_error(Material::Co.mean_free_path_m().unwrap(), 19.5 * NM) < 1e-15);
        assert_eq!(
            Material::Cu.published_bulk_resistivity_ohm_m(),
            Some(1.71e-8)
        );
        assert_eq!(
            Material::Ru.published_bulk_resistivity_ohm_m(),
            Some(7.6e-8)
        );
        assert_eq!(
            Material::Co.published_bulk_resistivity_ohm_m(),
            Some(5.6e-8)
        );
    }

    /// Aluminum and tungsten are declarable and carry no constant: nothing
    /// was read from a publication for either, so there is nothing to return.
    #[test]
    fn aluminum_and_tungsten_are_spelled_and_carry_no_parameters() {
        for (text, material) in [("\"al\"", Material::Al), ("\"w\"", Material::W)] {
            assert_eq!(serde_json::from_str::<Material>(text).unwrap(), material);
            assert_eq!(serde_json::to_string(&material).unwrap(), text);
            assert_eq!(material.mean_free_path_m(), None);
            assert_eq!(material.published_bulk_resistivity_ohm_m(), None);
        }
    }

    /// Issue #477: the temperature rule needs only the segment's σ and the
    /// user's α, so it holds for a metal with no sourced parameters —
    /// `σeff = σ / (1 + α (T − Tref))` — and the echo names that metal. The
    /// σ and α here are arbitrary inputs, not either metal's values. Every
    /// other field is what the same inputs give under a sourced metal's name.
    #[test]
    fn aluminum_and_tungsten_follow_the_temperature_rule_alone() {
        for (material, spelled, sigma, alpha) in [
            (Material::Al, "al", 3.0e7, 0.004),
            (Material::W, "w", 2.0e7, 0.005),
        ] {
            let mut model = assignment(material, Some(alpha));
            model.temperature_k = 400.0;
            model.reference_temperature_k = 300.0;
            let problem = modeled(1e-6, 5.0 * NM, sigma, model.clone());
            let report = effective_conductivity(&problem).unwrap().unwrap();
            let entry = &report.segments[0];
            assert_eq!(entry.material, material);
            assert_eq!(entry.model, SizeModel::Bulk);
            let expected = sigma / (1.0 + alpha * (400.0 - 300.0));
            assert!(relative_error(entry.effective_sigma_s_per_m, expected) < 1e-12);
            assert_eq!(entry.size_resistivity_ratio, 1.0);
            assert_eq!(entry.size_excess_ohm_m, 0.0);

            let (geometry, _) = effective_geometry(&problem).unwrap();
            assert_eq!(
                geometry.segment_defs()[0].sigma.to_bits(),
                entry.effective_sigma_s_per_m.to_bits(),
                "the solve takes the echoed σ"
            );

            // No scattering input was applied, so none is echoed.
            let mut json = serde_json::to_value(&report).unwrap();
            assert_eq!(json["segments"][0]["material"], spelled);
            for key in [
                "mean_free_path_m",
                "specularity",
                "grain_reflection",
                "grain_size_m",
            ] {
                assert!(
                    json["segments"][0].get(key).is_none(),
                    "`{key}` was not applied"
                );
            }

            // The metal's name is all that sets it apart from a sourced metal.
            for sourced in [Material::Cu, Material::Ru, Material::Co] {
                model.segments[0].as_mut().unwrap().material = sourced;
                let problem = modeled(1e-6, 5.0 * NM, sigma, model.clone());
                let other = effective_conductivity(&problem).unwrap().unwrap();
                json["segments"][0]["material"] = serde_json::to_value(sourced).unwrap();
                assert_eq!(json, serde_json::to_value(&other).unwrap(), "{sourced:?}");
                assert_eq!(
                    other.segments[0].effective_sigma_s_per_m.to_bits(),
                    entry.effective_sigma_s_per_m.to_bits()
                );
            }

            // At the reference temperature it is the identity, bit for bit.
            let problem = modeled(1e-6, 5.0 * NM, sigma, assignment(material, None));
            let (geometry, report) = effective_geometry(&problem).unwrap();
            assert!(matches!(geometry, Cow::Borrowed(_)));
            assert_eq!(
                report.unwrap().segments[0]
                    .effective_sigma_s_per_m
                    .to_bits(),
                sigma.to_bits()
            );
        }
    }

    /// Issue #477: a size effect needs a mean free path and scattering
    /// parameters, and none is sourced for aluminum or tungsten. The model is
    /// refused by name — at the reference temperature and away from it, at
    /// any dimensions, and beside a copper segment that would model — never
    /// solved with another metal's parameters.
    #[test]
    fn a_size_effect_without_sourced_parameters_is_refused() {
        for (material, metal) in [(Material::Al, "aluminum"), (Material::W, "tungsten")] {
            for (temperature_k, width, height) in [
                (293.15, 68.0 * NM, 45.0 * NM),
                (358.15, 68.0 * NM, 45.0 * NM),
                (293.15, 1e-4, 3.5e-5),
                (293.15, 5.0 * NM, 5.0 * NM),
            ] {
                let mut model = assignment(material, Some(0.004));
                model.size_effects = true;
                model.temperature_k = temperature_k;
                let error = effective_conductivity(&modeled(width, height, 5.8e7, model))
                    .expect_err("a size effect without sourced parameters cannot be modeled");
                assert!(error.contains("segment 0"), "{error}");
                assert!(error.contains(metal), "{error}");
                assert!(error.contains("size_effects"), "{error}");
                assert!(error.contains("mean free path"), "{error}");
                assert!(error.contains("scattering parameters"), "{error}");
            }

            // One unsourced segment refuses the whole model: the copper
            // segment before it would have modeled.
            let mut model = assignment(Material::Cu, None);
            model.size_effects = true;
            model.segments.push(Some(Assignment {
                material,
                alpha_per_k: None,
            }));
            let mut problem = modeled(68.0 * NM, 45.0 * NM, 5.8e7, model);
            problem.geometry = Geometry::from_parts(
                vec![
                    Node::new(0.0, 0.0, 0.0),
                    Node::new(1e-5, 0.0, 0.0),
                    Node::new(2e-5, 0.0, 0.0),
                ],
                vec![
                    SegmentDef::new(NodeId(0), NodeId(1), 68.0 * NM, 45.0 * NM, 5.8e7),
                    SegmentDef::new(NodeId(1), NodeId(2), 68.0 * NM, 45.0 * NM, 5.8e7),
                ],
            )
            .unwrap();
            let error = effective_geometry(&problem)
                .map(|_| ())
                .expect_err("one unsourced segment refuses the model");
            assert!(error.contains("segment 1"), "{error}");
            assert!(error.contains(metal), "{error}");

            // Assigned `null` instead, that segment keeps its σ and the
            // copper one models.
            problem.conductivity.as_mut().unwrap().segments[1] = None;
            let report = effective_conductivity(&problem).unwrap().unwrap();
            assert_eq!(report.segments.len(), 1);
            assert_eq!(report.segments[0].model, SizeModel::ChawlaEq6Wire);
        }
    }

    /// The echo carries every input that produced the effective σ.
    #[test]
    fn the_report_echoes_the_model_inputs() {
        let mut model = assignment(Material::Cu, Some(0.003_947));
        model.size_effects = true;
        model.temperature_k = 358.15;
        let problem = modeled(68.0 * NM, 45.0 * NM, 1.0 / 1.71e-8, model.clone());
        let report = effective_conductivity(&problem).unwrap().unwrap();
        assert_eq!(report.temperature_k, 358.15);
        assert_eq!(report.reference_temperature_k, 293.15);
        assert!(report.size_effects);
        let entry = &report.segments[0];
        assert_eq!(entry.model, SizeModel::ChawlaEq6Wire);
        assert_eq!(
            entry.mean_free_path_m,
            Some(Material::Cu.mean_free_path_m().unwrap())
        );
        assert_eq!(entry.specularity, Some(COPPER_SPECULARITY));
        assert_eq!(entry.grain_reflection, Some(COPPER_GRAIN_REFLECTION));
        assert_eq!(entry.grain_size_m, Some(COPPER_GRAIN_SIZE_M));
        assert_eq!((entry.width_m, entry.height_m), (68.0 * NM, 45.0 * NM));
        assert!(relative_error(entry.temperature_ratio, 1.0 + 0.003_947 * 65.0) < 1e-15);
        let json = serde_json::to_value(&report).unwrap();
        for key in [
            "segment",
            "material",
            "model",
            "assumptions",
            "reference_sigma_s_per_m",
            "alpha_per_k",
            "width_m",
            "height_m",
            "mean_free_path_m",
            "specularity",
            "grain_reflection",
            "grain_size_m",
            "temperature_ratio",
            "size_resistivity_ratio",
            "bulk_resistivity_ohm_m",
            "size_excess_ohm_m",
            "effective_resistivity_ohm_m",
            "effective_sigma_s_per_m",
        ] {
            assert!(
                json["segments"][0].get(key).is_some(),
                "the echo lacks `{key}`"
            );
        }
        assert_eq!(json["segments"][0]["model"], "chawla_eq6_wire");

        let wire_assumptions = json["segments"][0]["assumptions"].as_str().unwrap();
        assert!(wire_assumptions.contains("small-grain wire sample, not copper in general"));

        // Without size effects no scattering input was applied, so none is echoed.
        model.size_effects = false;
        let problem = modeled(68.0 * NM, 45.0 * NM, 1.0 / 1.71e-8, model);
        let json =
            serde_json::to_value(effective_conductivity(&problem).unwrap().unwrap()).unwrap();
        assert_eq!(json["segments"][0]["model"], "bulk");
        for key in [
            "mean_free_path_m",
            "specularity",
            "grain_reflection",
            "grain_size_m",
        ] {
            assert!(
                json["segments"][0].get(key).is_none(),
                "`{key}` was not applied"
            );
        }

        // A film echoes what a film applies — no grain-boundary input — and
        // the wide-film assumption the issue asks to be stated.
        let mut model = assignment(Material::Ru, None);
        model.size_effects = true;
        let problem = modeled(1e-6, 20.0 * NM, 5.8e7, model);
        let json =
            serde_json::to_value(effective_conductivity(&problem).unwrap().unwrap()).unwrap();
        let film = &json["segments"][0];
        assert_eq!(film["model"], "diffuse_film");
        assert_eq!(
            film["mean_free_path_m"],
            Material::Ru.mean_free_path_m().unwrap()
        );
        assert_eq!(film["specularity"], 0.0);
        for key in ["grain_reflection", "grain_size_m"] {
            assert!(film.get(key).is_none(), "a film applies no `{key}`");
        }
        let assumptions = film["assumptions"].as_str().unwrap();
        assert!(assumptions.contains("(0001) basal plane"));
        assert!(assumptions.contains("neglects sidewall and grain-boundary scattering"));
    }
}
