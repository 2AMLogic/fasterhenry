/* fasterhenry.org/workbench/ — Interactive Client-Side PEEC & 3-D |J| Workbench
 * Pure vanilla JS (zero frameworks, zero external requests). Talks to
 * workbench-worker.js running fasterhenry_wasm.wasm (wasm32-wasip1).
 */
(function () {
  "use strict";

  const root = document.getElementById("wb-root");
  if (!root) return;

  const MU0 = 4 * Math.PI * 1e-7;
  // 19 log-spaced frequencies: 100 kHz -> 10 GHz (3.6 pts/decade + exact decade hits)
  const SWEEP_FREQS = [
    1e5, 2.15443469e5, 4.64158883e5,
    1e6, 2.15443469e6, 4.64158883e6,
    1e7, 2.15443469e7, 3.16227766e7, 5.62341325e7,
    1e8, 1.77827941e8, 3.16227766e8, 5.62341325e8,
    1e9, 1.77827941e9, 3.16227766e9, 5.62341325e9,
    1e10
  ];

  const METALS = {
    cu: { label: "Cu (1 oz PCB, 5.80e7 S/m)", sigma: 5.8e7 },
    al: { label: "Al (3.77e7 S/m)", sigma: 3.77e7 },
    sky130_met5: { label: "SKY130 met5 AlCu (3.55e7 S/m)", sigma: 3.55e7 },
    nano_cu: { label: "Nanoscale Cu (Chawla + M-S)", sigma: 5.8e7, nano: "cu", alpha: 0.003947 },
    nano_ru: { label: "Nanoscale Ru(0001) (λ = 6.7 nm)", sigma: 1 / 7.6e-8, nano: "ru", alpha: 0.0038 },
    nano_co: { label: "Nanoscale Co(0001) (λ = 19.5 nm)", sigma: 1 / 5.6e-8, nano: "co", alpha: 0.0053 }
  };

  const state = {
    preset: "spiral",
    freqIdx: 14, // 1 GHz
    outTab: "spice",
    zExaggerate: false,
    showFlow: true,
    fasthenryCompat: true,
    spiral: {
      turns: 2.5,
      w_um: 200,
      t_um: 35,
      s_um: 140,
      din_mm: 1.2,
      metal: "cu",
      nw: 5,
      nh: 3
    },
    busbar: {
      len_mm: 8.0,
      w_um: 600,
      t_um: 180,
      gap_um: 220,
      mode: "diff", // diff (+1/-1), single (+1/0), common (+1/+1)
      nw: 7,
      nh: 5
    },
    plane: {
      slotted: true,
      hz_mm: 0.25,
      slot_mm: 6.35,
      w_mm: 0.26,
      mesh: "medium"
    },
    nanoscale: {
      material: "cu",
      w_nm: 68,
      h_nm: 45,
      len_um: 60,
      temp_k: 358.15,
      size_effects: true,
      nw: 5,
      nh: 5
    },
    customDeck: "",
    activeDeck: "",
    lastPayload: null,
    lastWallMs: 0,
    planeGhost: { solid: null, slotted: null },
    nanoGhost: { bulk: null, sized: null },
    greenhouseH: null,
    effectiveSigma: 5.8e7,
    holeRectMeters: null,
    cam: { yaw: -0.68, pitch: 0.56, zoom: 1.0, panX: 0, panY: 0 },
    hoverFil: -1,
    projectedQuads: []
  };

  // Honor ?preset= query link from Gallery or README
  try {
    const q = new URLSearchParams(window.location.search).get("preset");
    if (q && ["spiral", "busbar", "plane", "nanoscale", "custom"].includes(q)) {
      state.preset = q;
    }
  } catch (_) {}

  // ---- Formatting helpers --------------------------------------------------

  function fmtFreq(hz) {
    if (hz >= 1e9) return `${(hz / 1e9).toFixed(hz % 1e9 === 0 ? 0 : 2)} GHz`;
    if (hz >= 1e6) return `${(hz / 1e6).toFixed(hz % 1e6 === 0 ? 0 : 2)} MHz`;
    if (hz >= 1e3) return `${(hz / 1e3).toFixed(hz % 1e3 === 0 ? 0 : 1)} kHz`;
    return `${hz.toFixed(0)} Hz`;
  }

  function fmtInductance(h) {
    const abs = Math.abs(h);
    if (abs >= 1e-6) return `${(h * 1e6).toFixed(3)} µH`;
    if (abs >= 1e-9) return `${(h * 1e9).toFixed(3)} nH`;
    return `${(h * 1e12).toFixed(2)} pH`;
  }

  function fmtResistance(ohm) {
    const abs = Math.abs(ohm);
    if (abs >= 1) return `${ohm.toFixed(3)} Ω`;
    if (abs >= 1e-3) return `${(ohm * 1e3).toFixed(2)} mΩ`;
    return `${(ohm * 1e6).toFixed(1)} µΩ`;
  }

  function fmtDensity(j) {
    if (!Number.isFinite(j) || j <= 0) return "0 A/m²";
    if (j >= 1e9) return `${(j / 1e9).toFixed(2)} GA/m²`;
    if (j >= 1e6) return `${(j / 1e6).toFixed(2)} MA/m²`;
    if (j >= 1e3) return `${(j / 1e3).toFixed(1)} kA/m²`;
    return `${j.toExponential(2)} A/m²`;
  }

  function fmtLength(m) {
    if (m >= 1e-3) return `${(m * 1e3).toFixed(2)} mm`;
    if (m >= 1e-6) return `${(m * 1e6).toFixed(2)} µm`;
    return `${(m * 1e9).toFixed(1)} nm`;
  }

  // ---- Exact DC Rosa/Greenhouse segment-summation reference ----------------

  function rosaSelfInductance(len, w, t) {
    if (len <= 0) return 0;
    const wt = w + t;
    return (MU0 / (2 * Math.PI)) * len * (Math.log((2 * len) / wt) + 0.5 + (0.2235 * wt) / len);
  }

  function parallelFilMutual(a1, a2, b1, b2, d) {
    if (d <= 1e-15) return 0;
    const F = (u) => u * Math.asinh(u / d) - Math.hypot(u, d);
    return (MU0 / (4 * Math.PI)) * (F(b2 - a1) - F(b1 - a1) - F(b2 - a2) + F(b1 - a2));
  }

  function computeGreenhouseSpiral(segs, w, t) {
    let total = 0;
    for (let i = 0; i < segs.length; i++) {
      const s = segs[i];
      const dx = s.x2 - s.x1;
      const dy = s.y2 - s.y1;
      const len = Math.hypot(dx, dy);
      total += rosaSelfInductance(len, w, t);
    }
    for (let i = 0; i < segs.length; i++) {
      const a = segs[i];
      const adx = a.x2 - a.x1;
      const ady = a.y2 - a.y1;
      const horizA = Math.abs(adx) > Math.abs(ady);
      for (let j = i + 1; j < segs.length; j++) {
        const b = segs[j];
        const bdx = b.x2 - b.x1;
        const bdy = b.y2 - b.y1;
        const horizB = Math.abs(bdx) > Math.abs(bdy);
        if (horizA !== horizB) continue;
        if (horizA) {
          const d = Math.abs(a.y1 - b.y1);
          const aLo = Math.min(a.x1, a.x2), aHi = Math.max(a.x1, a.x2);
          const bLo = Math.min(b.x1, b.x2), bHi = Math.max(b.x1, b.x2);
          const sign = Math.sign(adx) * Math.sign(bdx);
          total += 2 * sign * parallelFilMutual(aLo, aHi, bLo, bHi, d);
        } else {
          const d = Math.abs(a.x1 - b.x1);
          const aLo = Math.min(a.y1, a.y2), aHi = Math.max(a.y1, a.y2);
          const bLo = Math.min(b.y1, b.y2), bHi = Math.max(b.y1, b.y2);
          const sign = Math.sign(ady) * Math.sign(bdy);
          total += 2 * sign * parallelFilMutual(aLo, aHi, bLo, bHi, d);
        }
      }
    }
    return total;
  }

  // ---- Parametric Deck Generators ------------------------------------------

  function buildSpiralRequest() {
    const p = state.spiral;
    const metal = METALS[p.metal] || METALS.cu;
    const isNano = Boolean(metal.nano);
    // Scale down to nanoscale µm/nm dimensions when a nanoscale metal is chosen, or use standard PCB/IC scale
    const scale = isNano ? 1e-3 : (p.metal === "sky130_met5" ? 0.1 : 1.0);
    const w = Math.max(isNano ? 60e-9 : 1e-6, p.w_um * 1e-6 * scale);
    const t = p.metal === "sky130_met5" ? 1.26e-6 : Math.max(isNano ? 45e-9 : 1e-6, p.t_um * 1e-6 * scale);
    const s = p.s_um * 1e-6 * scale;
    const pitch = w + s;
    // Clear inner opening is d_in, so inner centerline half-span is d_in/2 + w/2
    const r0 = (p.din_mm * 1e-3 * scale) * 0.5 + w * 0.5;
    const halfSteps = Math.round(p.turns * 4); // 4 orthogonal legs per turn

    let x = -r0, y = -r0;
    const pts = [{ x, y }];
    // True corner-started outward Archimedean square spiral: uniform gap s on all 4 sides
    for (let k = 0; k < halfSteps; k++) {
      const dir = k % 4;
      const stepLen = 2 * r0 + Math.floor(k / 2) * pitch;
      if (dir === 0) y += stepLen;
      else if (dir === 1) x += stepLen;
      else if (dir === 2) y -= stepLen;
      else x -= stepLen;
      pts.push({ x, y });
    }

    const segs = [];
    for (let i = 0; i < pts.length - 1; i++) {
      segs.push({ x1: pts[i].x, y1: pts[i].y, x2: pts[i + 1].x, y2: pts[i + 1].y });
    }
    state.greenhouseH = computeGreenhouseSpiral(segs, w, t);
    state.holeRectMeters = null;
    state.effectiveSigma = metal.sigma;

    const lines = [
      `* Planar square spiral inductor (${p.turns} turns, ${metal.label})`,
      `.title planar_square_spiral`,
      `.units m`,
      `.default z=0 w=${w.toExponential(4)} h=${t.toExponential(4)} sigma=${metal.sigma.toExponential(4)} nwinc=${p.nw} nhinc=${p.nh} rw=1.8 rh=1.8`
    ];
    pts.forEach((pt, idx) => {
      lines.push(`n${idx} x=${pt.x.toExponential(5)} y=${pt.y.toExponential(5)}`);
    });
    for (let i = 0; i < pts.length - 1; i++) {
      lines.push(`e${i + 1} n${i} n${i + 1}`);
    }
    lines.push(`.external n0 n${pts.length - 1} spiral`);
    lines.push(`.freq fmin=1e5 fmax=1e10 ndec=4`);
    lines.push(`.end`);

    const req = {
      deck: lines.join("\n"),
      frequencies_hz: SWEEP_FREQS,
      subckt_name: "planar_spiral"
    };
    if (isNano) {
      req.conductivity = {
        temperature_k: 358.15,
        reference_temperature_k: 293.15,
        size_effects: true,
        segments: segs.map(() => ({ material: metal.nano, alpha_per_k: metal.alpha }))
      };
    }
    return req;
  }

  function buildBusbarRequest() {
    const p = state.busbar;
    const len = p.len_mm * 1e-3;
    const w = p.w_um * 1e-6;
    const t = p.t_um * 1e-6;
    const gap = p.gap_um * 1e-6;
    const pitchY = w + gap;
    const sigma = 5.8e7;
    state.greenhouseH = null;
    state.holeRectMeters = null;
    state.effectiveSigma = sigma;

    const lines = [
      `* Coupled copper busbar / differential pair (gap=${p.gap_um} um, w=${p.w_um} um, t=${p.t_um} um)`,
      `.title coupled_busbar`,
      `.units m`,
      `.default sigma=${sigma.toExponential(3)} w=${w.toExponential(4)} h=${t.toExponential(4)} nwinc=${p.nw} nhinc=${p.nh} rw=1.9 rh=1.9`,
      `na1 x=0 y=${(-pitchY / 2).toExponential(5)} z=0`,
      `na2 x=${len.toExponential(5)} y=${(-pitchY / 2).toExponential(5)} z=0`,
      `nb1 x=0 y=${(pitchY / 2).toExponential(5)} z=0`,
      `nb2 x=${len.toExponential(5)} y=${(pitchY / 2).toExponential(5)} z=0`,
      `ebar1 na1 na2 wx=0 wy=1 wz=0`,
      `ebar2 nb1 nb2 wx=0 wy=1 wz=0`,
      `.external na1 na2 bar1`,
      `.external nb1 nb2 bar2`,
      `.freq fmin=1e5 fmax=1e10 ndec=4`,
      `.end`
    ];

    const excitation =
      p.mode === "diff"
        ? [[1, 0], [-1, 0]]
        : p.mode === "common"
          ? [[1, 0], [1, 0]]
          : [[1, 0], [0, 0]];

    return {
      deck: lines.join("\n"),
      frequencies_hz: SWEEP_FREQS,
      excitation,
      subckt_name: "coupled_busbar"
    };
  }

  function buildPlaneRequest(forceSlotted) {
    const p = state.plane;
    const slotted = typeof forceSlotted === "boolean" ? forceSlotted : p.slotted;
    const nx = p.mesh === "fine" ? 24 : p.mesh === "coarse" ? 14 : 20;
    const ny = p.mesh === "fine" ? 20 : p.mesh === "coarse" ? 12 : 16;
    const hz = p.hz_mm;
    const slotHi = Math.min(7.5, Math.max(2.0, p.slot_mm));
    state.greenhouseH = null;
    state.effectiveSigma = 5.8e7;
    state.holeRectMeters = slotted
      ? { x1: 4.6e-3, y1: 0, x2: 5.4e-3, y2: slotHi * 1e-3, z: 0 }
      : null;

    const lines = [
      `* Signal trace (8 mm) over ${slotted ? "SLOTTED (.hole moat)" : "SOLID"} copper ground plane (10 x 8 mm)`,
      `.units mm`,
      `.default sigma=5.8e4`,
      `Gp 0 0 0.0175 10 8 0.0175 0.035 nx=${nx} ny=${ny}`
    ];
    if (slotted) {
      lines.push(`.hole Gp 4.6 0.0 5.4 ${slotHi.toFixed(2)}`);
    }
    lines.push(
      `.contact Gp 0.5 1.0 1.5 2.0`,
      `.contact Gp 8.5 1.0 9.5 2.0`,
      `Np x=1 y=1.5 z=${hz.toFixed(3)}`,
      `Nn x=1 y=1.5 z=0`,
      `Nt2 x=9 y=1.5 z=${hz.toFixed(3)}`,
      `Nl2 x=9 y=1.5 z=0`,
      `Etrace Np Nt2 w=${p.w_mm.toFixed(3)} h=0.035 nwinc=5 nhinc=2`,
      `Evia2 Nt2 Nl2 w=0.2 h=0.2`,
      `.external Np Nn trace_loop`,
      `.freq fmin=1e5 fmax=1e10 ndec=4`,
      `.end`
    );

    return {
      deck: lines.join("\n"),
      frequencies_hz: SWEEP_FREQS,
      subckt_name: slotted ? "trace_slotted_gnd" : "trace_solid_gnd"
    };
  }

  function buildNanoscaleRequest(forceSizeEffects) {
    const p = state.nanoscale;
    const sizeEffects = typeof forceSizeEffects === "boolean" ? forceSizeEffects : p.size_effects;
    const matKey = `nano_${p.material}`;
    const metal = METALS[matKey] || METALS.nano_cu;
    // Chawla Eq. (6) for Cu requires w > 39 nm and h > 39 nm
    const w_nm = p.material === "cu" ? Math.max(42, p.w_nm) : p.w_nm;
    const h_nm = p.material === "cu" ? Math.max(42, p.h_nm) : p.h_nm;
    const w_um = w_nm * 1e-3;
    const h_um = h_nm * 1e-3;
    const sigma_um = metal.sigma * 1e-6; // S/um
    state.greenhouseH = null;
    state.holeRectMeters = null;
    state.effectiveSigma = metal.sigma;

    const lines = [
      `* Nanoscale on-chip interconnect (${p.material.toUpperCase()}, ${w_nm} nm x ${h_nm} nm, L=${p.len_um} um, T=${p.temp_k.toFixed(2)} K)`,
      `* Bulk reference sigma=${metal.sigma.toExponential(3)} S/m; size_effects=${sizeEffects}`,
      `.units um`,
      `.default sigma=${sigma_um.toExponential(5)} nwinc=${p.nw} nhinc=${p.nh} rw=1.7 rh=1.7`,
      `n1 x=0 y=0 z=0`,
      `n2 x=${p.len_um.toFixed(2)} y=0 z=0`,
      `eline n1 n2 w=${w_um.toFixed(4)} h=${h_um.toFixed(4)} wx=0 wy=1 wz=0`,
      `.external n1 n2 interconnect`,
      `.freq fmin=1e5 fmax=1e10 ndec=4`,
      `.end`
    ];

    return {
      deck: lines.join("\n"),
      frequencies_hz: SWEEP_FREQS,
      subckt_name: `nano_${p.material}_${w_nm}x${h_nm}nm`,
      conductivity: {
        temperature_k: p.temp_k,
        reference_temperature_k: 293.15,
        size_effects: sizeEffects,
        segments: [{ material: p.material, alpha_per_k: metal.alpha }]
      }
    };
  }

  // ---- Parameter Control Rack UI -------------------------------------------

  const paramsEl = document.getElementById("wb-params");
  const codeArea = document.getElementById("wb-code-area");
  const runDeckBtn = document.getElementById("wb-run-deck-btn");
  const exportDrawer = document.getElementById("wb-export-drawer");

  function sliderCtrl(label, valText, min, max, step, val, onInput) {
    const wrap = document.createElement("div");
    wrap.className = "wb-ctrl";
    const top = document.createElement("div");
    top.className = "wb-ctrl-top";
    const lab = document.createElement("span");
    lab.className = "wb-label";
    lab.textContent = label;
    const ro = document.createElement("span");
    ro.className = "wb-val";
    ro.textContent = valText;
    top.append(lab, ro);
    const inp = document.createElement("input");
    inp.type = "range";
    inp.min = String(min);
    inp.max = String(max);
    inp.step = String(step);
    inp.value = String(val);
    inp.setAttribute("aria-label", label);
    inp.addEventListener("input", () => {
      const num = Number(inp.value);
      ro.textContent = onInput(num);
      scheduleSolve();
    });
    wrap.append(top, inp);
    return wrap;
  }

  function selectCtrl(label, options, current, onChange) {
    const wrap = document.createElement("div");
    wrap.className = "wb-ctrl";
    const top = document.createElement("div");
    top.className = "wb-ctrl-top";
    const lab = document.createElement("span");
    lab.className = "wb-label";
    lab.textContent = label;
    top.append(lab);
    const sel = document.createElement("select");
    sel.className = "wb-select";
    sel.setAttribute("aria-label", label);
    for (const [val, text] of options) {
      const opt = document.createElement("option");
      opt.value = val;
      opt.textContent = text;
      if (val === current) opt.selected = true;
      sel.append(opt);
    }
    sel.addEventListener("change", () => {
      onChange(sel.value);
      renderControls();
      scheduleSolve();
    });
    wrap.append(top, sel);
    return wrap;
  }

  function toggleCtrl(label, activeText, inactiveText, isActive, onToggle) {
    const wrap = document.createElement("div");
    wrap.className = "wb-ctrl wb-ctrl-wide";
    const top = document.createElement("div");
    top.className = "wb-ctrl-top";
    const lab = document.createElement("span");
    lab.className = "wb-label";
    lab.textContent = label;
    top.append(lab);
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `wb-toggle-btn ${isActive ? "is-hot" : ""}`;
    btn.textContent = isActive ? activeText : inactiveText;
    btn.addEventListener("click", () => {
      onToggle(!isActive);
      renderControls();
      if (debounceTimer) clearTimeout(debounceTimer);
      executeSolve();
    });
    wrap.append(top, btn);
    return wrap;
  }

  function renderControls() {
    paramsEl.innerHTML = "";
    if (state.preset === "spiral") {
      const p = state.spiral;
      paramsEl.append(
        sliderCtrl("Turns N", `${p.turns}`, 1.5, 4.5, 0.5, p.turns, (v) => { p.turns = v; return `${v}`; }),
        sliderCtrl("Width w", `${p.w_um} µm`, 60, 400, 10, p.w_um, (v) => { p.w_um = v; return `${v} µm`; }),
        sliderCtrl("Thickness t", `${p.t_um} µm`, 4, 70, 2, p.t_um, (v) => { p.t_um = v; return `${v} µm`; }),
        sliderCtrl("Spacing s", `${p.s_um} µm`, 50, 300, 10, p.s_um, (v) => { p.s_um = v; return `${v} µm`; }),
        sliderCtrl("Inner d_in", `${p.din_mm.toFixed(1)} mm`, 0.6, 3.0, 0.1, p.din_mm, (v) => { p.din_mm = v; return `${v.toFixed(1)} mm`; }),
        selectCtrl("Conductor metal", Object.entries(METALS).map(([k, m]) => [k, m.label]), p.metal, (v) => { p.metal = v; })
      );
    } else if (state.preset === "busbar") {
      const p = state.busbar;
      paramsEl.append(
        selectCtrl("Port excitation", [
          ["diff", "Differential (+1 A / −1 A)"],
          ["single", "Single-ended (+1 A / open)"],
          ["common", "Common-mode (+1 A / +1 A)"]
        ], p.mode, (v) => { p.mode = v; }),
        sliderCtrl("Length ℓ", `${p.len_mm.toFixed(1)} mm`, 2, 20, 0.5, p.len_mm, (v) => { p.len_mm = v; return `${v.toFixed(1)} mm`; }),
        sliderCtrl("Width w", `${p.w_um} µm`, 150, 1500, 50, p.w_um, (v) => { p.w_um = v; return `${v} µm`; }),
        sliderCtrl("Thickness t", `${p.t_um} µm`, 35, 450, 15, p.t_um, (v) => { p.t_um = v; return `${v} µm`; }),
        sliderCtrl("Edge gap g", `${p.gap_um} µm`, 50, 1500, 25, p.gap_um, (v) => { p.gap_um = v; return `${v} µm`; }),
        sliderCtrl("Filaments nw×nh", `${p.nw}×${p.nh}`, 3, 9, 2, p.nw, (v) => { p.nw = v; p.nh = Math.max(3, v - 2); return `${p.nw}×${p.nh}`; })
      );
    } else if (state.preset === "plane") {
      const p = state.plane;
      paramsEl.append(
        toggleCtrl(
          "Ground return path (.hole slot)",
          "SLOTTED GROUND (.hole active: return detour)",
          "SOLID GROUND (direct image return under trace)",
          p.slotted,
          (v) => { p.slotted = v; }
        ),
        sliderCtrl("Trace height h_z", `${p.hz_mm.toFixed(2)} mm`, 0.10, 0.60, 0.01, p.hz_mm, (v) => {
          p.hz_mm = v;
          state.planeGhost = { solid: null, slotted: null };
          return `${v.toFixed(2)} mm`;
        }),
        sliderCtrl("Slot depth y_max", `${p.slot_mm.toFixed(2)} mm`, 2.0, 7.3, 0.05, p.slot_mm, (v) => {
          p.slot_mm = v;
          state.planeGhost.slotted = null;
          return `${v.toFixed(2)} mm`;
        }),
        sliderCtrl("Trace width w", `${p.w_mm.toFixed(2)} mm`, 0.14, 0.60, 0.02, p.w_mm, (v) => {
          p.w_mm = v;
          state.planeGhost = { solid: null, slotted: null };
          return `${v.toFixed(2)} mm`;
        }),
        selectCtrl("Plane PEEC grid", [
          ["coarse", "14 × 12 cells (~400 fil)"],
          ["medium", "20 × 16 cells (~760 fil)"],
          ["fine", "24 × 20 cells (~1080 fil)"]
        ], p.mesh, (v) => {
          p.mesh = v;
          state.planeGhost = { solid: null, slotted: null };
        })
      );
    } else if (state.preset === "nanoscale") {
      const p = state.nanoscale;
      if (p.material === "cu") {
        p.w_nm = Math.max(42, p.w_nm);
        p.h_nm = Math.max(42, p.h_nm);
      }
      const minDim = p.material === "cu" ? 42 : 16;
      paramsEl.append(
        selectCtrl("Interconnect metal", [
          ["cu", "Cu: Chawla Eq. (6) wire + Mayadas-Shatzkes (lambda = 39 nm)"],
          ["ru", "Ru(0001): Fuchs-Sondheimer film (lambda = 6.7 nm)"],
          ["co", "Co(0001): Fuchs-Sondheimer film (lambda = 19.5 nm)"]
        ], p.material, (v) => {
          p.material = v;
          state.nanoGhost = { bulk: null, sized: null };
        }),
        toggleCtrl(
          "Surface + grain-boundary scattering",
          "SIZE EFFECTS ON (Chawla / Fuchs–Sondheimer)",
          "BULK CONDUCTIVITY ONLY (no scattering)",
          p.size_effects,
          (v) => { p.size_effects = v; }
        ),
        sliderCtrl("Linewidth w", `${p.w_nm} nm`, minDim, 350, 2, p.w_nm, (v) => {
          p.w_nm = v;
          state.nanoGhost = { bulk: null, sized: null };
          return `${v} nm`;
        }),
        sliderCtrl("Thickness h", `${p.h_nm} nm`, minDim, 180, 2, p.h_nm, (v) => {
          p.h_nm = v;
          state.nanoGhost = { bulk: null, sized: null };
          return `${v} nm`;
        }),
        sliderCtrl("Length ℓ", `${p.len_um} µm`, 10, 200, 5, p.len_um, (v) => {
          p.len_um = v;
          state.nanoGhost = { bulk: null, sized: null };
          return `${v} µm`;
        }),
        sliderCtrl("Temperature T", `${p.temp_k.toFixed(0)} K (${(p.temp_k - 273.15).toFixed(0)} °C)`, 250, 425, 5, p.temp_k, (v) => {
          p.temp_k = v;
          state.nanoGhost = { bulk: null, sized: null };
          return `${v.toFixed(0)} K (${(v - 273.15).toFixed(0)} °C)`;
        })
      );
    } else {
      const note = document.createElement("div");
      note.className = "wb-custom-note";
      note.innerHTML =
        "Edit the FastHenry <code>.inp</code> deck or JSON problem document below (or drag &amp; drop a file onto the editor), then press <strong>Solve edited deck</strong>.";
      paramsEl.append(note);
      if (state.outTab !== "inp") {
        setOutTab("inp");
      }
    }
    const editable = state.preset === "custom" && state.outTab === "inp";
    codeArea.readOnly = !editable;
    runDeckBtn.hidden = !editable;
  }

  // ---- Web Worker Solver Bridge --------------------------------------------

  const wasmUrl = root.dataset.wasmUrl || "/assets/wasm/fasterhenry_wasm.wasm";
  const workerUrl = root.dataset.workerUrl || "/assets/workbench-worker.js";
  const worker = new Worker(workerUrl);
  let nextReqId = 1;
  const pending = new Map();
  let debounceTimer = null;

  worker.onmessage = (ev) => {
    const msg = ev.data || {};
    const cb = pending.get(msg.id);
    if (!cb) return;
    pending.delete(msg.id);
    if (msg.type === "error") cb.reject(new Error(msg.error));
    else cb.resolve(msg);
  };

  function callWorker(payload) {
    const id = nextReqId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      worker.postMessage({ id, wasmUrl, ...payload });
    });
  }

  function currentRequest() {
    if (state.preset === "spiral") return buildSpiralRequest();
    if (state.preset === "busbar") return buildBusbarRequest();
    if (state.preset === "plane") return buildPlaneRequest();
    if (state.preset === "nanoscale") return buildNanoscaleRequest();
    const raw = (state.customDeck || state.activeDeck || "").trim();
    if (raw.startsWith("{")) {
      return {
        problem: JSON.parse(raw),
        subckt_name: "custom_problem"
      };
    }
    return {
      deck: raw,
      fasthenry_compat: state.fasthenryCompat,
      subckt_name: "custom_deck"
    };
  }

  function scheduleSolve(immediate) {
    if (debounceTimer) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(executeSolve, immediate ? 0 : 35);
  }

  let activeSolveToken = 0;

  async function executeSolve() {
    const token = ++activeSolveToken;
    const stEl = document.getElementById("wb-st-state");
    const errEl = document.getElementById("wb-error");
    stEl.textContent = "Solving PEEC…";

    let req;
    try {
      req = currentRequest();
    } catch (err) {
      errEl.hidden = false;
      errEl.textContent = `Input error: ${err.message || err}`;
      stEl.textContent = "Input error";
      return;
    }

    if (req.deck && state.preset !== "custom") {
      state.activeDeck = req.deck;
      state.customDeck = req.deck;
    } else if (req.deck) {
      state.activeDeck = req.deck;
    }

    try {
      const { response, wallMs } = await callWorker({ type: "solve", request: req });
      if (token !== activeSolveToken) return;
      if (response.status === "error") {
        errEl.hidden = false;
        errEl.textContent = response.error;
        stEl.textContent = "Deck error";
        return;
      }
      errEl.hidden = true;
      state.lastPayload = response;
      state.lastWallMs = wallMs;

      if (response.conductivity_report && response.conductivity_report.segments.length > 0) {
        state.effectiveSigma = response.conductivity_report.segments[0].effective_sigma_s_per_m;
      }

      // Clamp freqIdx if custom deck returned a different sweep length
      if (state.freqIdx >= response.by_frequency.length) {
        state.freqIdx = response.by_frequency.length - 1;
      }
      const freqSlider = document.getElementById("wb-freq-idx");
      freqSlider.max = String(Math.max(0, response.by_frequency.length - 1));
      freqSlider.value = String(state.freqIdx);

      // Populate complementary ghost curve on Plane or Nanoscale so VNA shows delta immediately
      if (state.preset === "plane") {
        const key = state.plane.slotted ? "slotted" : "solid";
        const otherKey = state.plane.slotted ? "solid" : "slotted";
        state.planeGhost[key] = response;
        if (!state.planeGhost[otherKey]) {
          const ghostReq = buildPlaneRequest(!state.plane.slotted);
          // Restore holeRectMeters for the active state
          state.holeRectMeters = state.plane.slotted
            ? { x1: 4.6e-3, y1: 0, x2: 5.4e-3, y2: Math.min(7.5, Math.max(2.0, state.plane.slot_mm)) * 1e-3, z: 0 }
            : null;
          callWorker({ type: "solve", request: ghostReq }).then((g) => {
            if (g.response && g.response.status === "ok" && token === activeSolveToken) {
              state.planeGhost[otherKey] = g.response;
              drawVna();
              updateTelemetry();
            }
          }).catch(() => {});
        }
      } else if (state.preset === "nanoscale") {
        const key = state.nanoscale.size_effects ? "sized" : "bulk";
        const otherKey = state.nanoscale.size_effects ? "bulk" : "sized";
        state.nanoGhost[key] = response;
        if (!state.nanoGhost[otherKey]) {
          const ghostReq = buildNanoscaleRequest(!state.nanoscale.size_effects);
          callWorker({ type: "solve", request: ghostReq }).then((g) => {
            if (g.response && g.response.status === "ok" && token === activeSolveToken) {
              state.nanoGhost[otherKey] = g.response;
              drawVna();
            }
          }).catch(() => {});
        }
      }

      updateAllViews();
    } catch (err) {
      if (token !== activeSolveToken) return;
      errEl.hidden = false;
      errEl.textContent = `Solver error: ${err.message || err}`;
      stEl.textContent = "Error";
    }
  }

  // ---- Telemetry & Export View ---------------------------------------------

  function extractMetricsAt(payload, idx) {
    const frame = payload.by_frequency[idx];
    const f = frame.frequency_hz;
    const omega = 2 * Math.PI * f;
    const z11 = frame.z_ohm[0][0];
    const r11 = z11[0];
    const l11 = f > 0 ? z11[1] / omega : 0;
    const q11 = r11 > 0 && f > 0 ? Math.abs(z11[1]) / r11 : 0;
    let m12 = 0, k = 0, lDiff = 0, rDiff = r11;
    if (payload.ports.length >= 2 && f > 0) {
      const z22 = frame.z_ohm[1][1];
      const z12 = frame.z_ohm[0][1];
      const z21 = frame.z_ohm[1][0];
      const l22 = z22[1] / omega;
      m12 = z12[1] / omega;
      const denom = Math.sqrt(Math.max(0, l11 * l22));
      k = denom > 0 ? m12 / denom : 0;
      lDiff = l11 + l22 - (z12[1] + z21[1]) / omega;
      rDiff = z11[0] + z22[0] - z12[0] - z21[0];
    }
    return { f, r11, l11, q11, m12, k, lDiff, rDiff };
  }

  function updateTelemetry() {
    const p = state.lastPayload;
    if (!p || !p.by_frequency.length) return;
    const frame = p.by_frequency[state.freqIdx];
    const m = extractMetricsAt(p, state.freqIdx);

    document.getElementById("wb-freq-val").textContent = fmtFreq(m.f);

    document.getElementById("wb-st-state").textContent =
      `OK (${p.solver})`;
    document.getElementById("wb-st-mesh").textContent =
      `${p.counts.filaments} fil · ${p.counts.internal_meshes} loops · ${p.counts.ports}p`;
    document.getElementById("wb-st-time").textContent =
      `${p.timing_ms.total_ms.toFixed(1)} ms`;

    if (state.preset === "busbar" && p.ports.length >= 2) {
      document.getElementById("wb-st-rlq").textContent =
        `L₁₁ ${fmtInductance(m.l11)} · M₁₂ ${fmtInductance(m.m12)} · k=${m.k.toFixed(3)} · L_diff ${fmtInductance(m.lDiff)}`;
    } else if (state.preset === "plane") {
      let deltaTxt = "";
      if (state.planeGhost.solid && state.planeGhost.slotted) {
        const ls = extractMetricsAt(state.planeGhost.solid, state.freqIdx).l11;
        const lh = extractMetricsAt(state.planeGhost.slotted, state.freqIdx).l11;
        const pct = ls > 0 ? ((lh - ls) / ls) * 100 : 0;
        deltaTxt = ` (solid ${fmtInductance(ls)} ↔ slot ${fmtInductance(lh)}, +${pct.toFixed(0)}%)`;
      }
      document.getElementById("wb-st-rlq").textContent =
        `L_loop ${fmtInductance(m.l11)} · R ${fmtResistance(m.r11)}${deltaTxt}`;
    } else if (state.preset === "nanoscale" && p.conductivity_report && p.conductivity_report.segments[0]) {
      const seg = p.conductivity_report.segments[0];
      const rhoBulkUohmCm = seg.bulk_resistivity_ohm_m * 1e8;
      const rhoEffUohmCm = seg.effective_resistivity_ohm_m * 1e8;
      document.getElementById("wb-st-rlq").textContent =
        `R ${fmtResistance(m.r11)} · L ${fmtInductance(m.l11)} · ρ_eff ${rhoEffUohmCm.toFixed(2)} µΩ·cm (${seg.size_resistivity_ratio.toFixed(2)}× bulk ${rhoBulkUohmCm.toFixed(2)})`;
    } else {
      const gh = state.greenhouseH ? ` · DC ref ${fmtInductance(state.greenhouseH)}` : "";
      document.getElementById("wb-st-rlq").textContent =
        `L ${fmtInductance(m.l11)} · R ${fmtResistance(m.r11)} · Q=${m.q11.toFixed(1)}${gh}`;
    }

    let jPeak = 0;
    for (const c of frame.conductors) {
      if (c.peak_current_density > jPeak) jPeak = c.peak_current_density;
    }
    const delta = m.f > 0 ? 1 / Math.sqrt(Math.PI * m.f * MU0 * state.effectiveSigma) : Infinity;
    document.getElementById("wb-st-jpeak").textContent =
      `${fmtDensity(jPeak)} · δ=${Number.isFinite(delta) ? fmtLength(delta) : "∞"}`;
    document.getElementById("wb-st-pbal").textContent =
      `${frame.power_balance.relative_residual.toExponential(2)}`;

    updateExportText();
  }

  function updateExportText() {
    const p = state.lastPayload;
    if (!p) return;
    const frame = p.by_frequency[state.freqIdx];
    const labelEl = document.getElementById("wb-out-label");
    const editable = state.preset === "custom" && state.outTab === "inp";
    codeArea.readOnly = !editable;
    runDeckBtn.hidden = !editable;

    if (state.outTab === "spice") {
      labelEl.innerHTML =
        `Lumped <code>ngspice .subckt</code> stamp at <strong>${fmtFreq(frame.frequency_hz)}</strong> (coupled inductors + <code>H</code> resistive sources)`;
      codeArea.value = frame.spice_subckt;
    } else if (state.outTab === "inp") {
      labelEl.innerHTML = editable
        ? `Editable FastHenry <code>.inp</code> deck (or JSON problem): edit and press <strong>Solve edited deck</strong>`
        : `Generated FastHenry <code>.inp</code> deck for active template`;
      if (!editable || !codeArea.matches(":focus")) {
        codeArea.value = state.activeDeck;
      }
    } else {
      labelEl.innerHTML =
        `Canonical <code>fasterhenry</code> JSON result (<code>SweepResult</code> + <code>currents</code>${p.conductivity_report ? " + <code>conductivity</code>" : ""})`;
      codeArea.value = JSON.stringify(p.cli_json, null, 2);
    }
  }

  function setOutTab(tab) {
    state.outTab = tab;
    document.querySelectorAll("[data-out]").forEach((b) => {
      b.classList.toggle("is-on", b.dataset.out === tab);
    });
    updateExportText();
  }

  // ---- Colormap (2AM nocturnal thermal-neon LUT) ---------------------------

  const COLOR_STOPS = [
    [0.00, [22, 27, 36]],    // #161b24 --night-800
    [0.25, [42, 168, 176]],  // #2aa8b0 --neon-cyan-dim
    [0.50, [62, 224, 232]],  // #3ee0e8 --neon-cyan
    [0.72, [198, 205, 214]], // #c6cdd6 --fog-200
    [1.00, [255, 160, 40]]   // #ffa028 --neon-orange
  ];

  function sampleColormap(t, shade) {
    const u = Math.max(0, Math.min(1, t));
    let rgb = COLOR_STOPS[COLOR_STOPS.length - 1][1];
    for (let i = 0; i < COLOR_STOPS.length - 1; i++) {
      const [t0, c0] = COLOR_STOPS[i];
      const [t1, c1] = COLOR_STOPS[i + 1];
      if (u <= t1) {
        const a = (u - t0) / (t1 - t0 || 1);
        rgb = [
          c0[0] + (c1[0] - c0[0]) * a,
          c0[1] + (c1[1] - c0[1]) * a,
          c0[2] + (c1[2] - c0[2]) * a
        ];
        break;
      }
    }
    const s = shade === undefined ? 1 : shade;
    return `rgb(${Math.round(rgb[0] * s)},${Math.round(rgb[1] * s)},${Math.round(rgb[2] * s)})`;
  }

  // ---- Interactive 3-D Filament |J| Viewport -------------------------------

  const canvas3d = document.getElementById("wb-canvas-3d");
  const ctx3d = canvas3d.getContext("2d");

  function prepHiDpi(canvas, ctx) {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(200, Math.round(rect.width));
    const h = Math.max(140, Math.round(rect.height));
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return { w, h };
  }

  function draw3d() {
    const { w: W, h: H } = prepHiDpi(canvas3d, ctx3d);
    ctx3d.fillStyle = "#0b0e13";
    ctx3d.fillRect(0, 0, W, H);

    const p = state.lastPayload;
    if (!p || !p.filaments.length || !p.by_frequency.length) return;
    const fils = p.filaments;
    const frame = p.by_frequency[state.freqIdx];
    const jArr = frame.j_abs;
    const iReArr = frame.i_re;

    // Determine raw bounding box in world coordinates
    let rawMinX = Infinity, rawMinY = Infinity, rawMinZ = Infinity;
    let rawMaxX = -Infinity, rawMaxY = -Infinity, rawMaxZ = -Infinity;
    for (let k = 0; k < fils.length; k++) {
      const f = fils[k];
      const hw = f.width * 0.5, hh = f.height * 0.5;
      const pad = Math.max(hw, hh);
      rawMinX = Math.min(rawMinX, f.start[0] - pad, f.end[0] - pad);
      rawMaxX = Math.max(rawMaxX, f.start[0] + pad, f.end[0] + pad);
      rawMinY = Math.min(rawMinY, f.start[1] - pad, f.end[1] - pad);
      rawMaxY = Math.max(rawMaxY, f.start[1] + pad, f.end[1] + pad);
      rawMinZ = Math.min(rawMinZ, f.start[2] - pad, f.end[2] - pad);
      rawMaxZ = Math.max(rawMaxZ, f.start[2] + pad, f.end[2] + pad);
    }
    const rawSpanXY = Math.max(rawMaxX - rawMinX, rawMaxY - rawMinY, 1e-12);

    // Reconstruct per-segment centerlines & cross-section spans to form water-tight
    // 45-degree mitered corners where two orthogonal planar segments meet.
    const segMap = new Map();
    for (let k = 0; k < fils.length; k++) {
      const f = fils[k];
      const sid = f.segment;
      const area = Math.max(1e-24, f.width * f.height);
      let info = segMap.get(sid);
      if (!info) {
        info = {
          sid,
          areaSum: 0,
          sx: 0, sy: 0, sz: 0,
          ex: 0, ey: 0, ez: 0,
          uMin: Infinity, uMax: -Infinity,
          zTop: -Infinity,
          filIds: []
        };
        segMap.set(sid, info);
      }
      info.areaSum += area;
      info.sx += f.start[0] * area;
      info.sy += f.start[1] * area;
      info.sz += f.start[2] * area;
      info.ex += f.end[0] * area;
      info.ey += f.end[1] * area;
      info.ez += f.end[2] * area;
      const u = f.start[0] * f.width_dir[0] + f.start[1] * f.width_dir[1] + f.start[2] * f.width_dir[2];
      info.uMin = Math.min(info.uMin, u - f.width * 0.5);
      info.uMax = Math.max(info.uMax, u + f.width * 0.5);
      info.zTop = Math.max(info.zTop, f.start[2] + f.height * 0.5, f.end[2] + f.height * 0.5);
      info.filIds.push(k);
    }

    const segInfos = Array.from(segMap.values());
    let maxSegW = 0;
    for (const s of segInfos) {
      const inv = 1 / s.areaSum;
      s.start = [s.sx * inv, s.sy * inv, s.sz * inv];
      s.end = [s.ex * inv, s.ey * inv, s.ez * inv];
      const dx = s.end[0] - s.start[0];
      const dy = s.end[1] - s.start[1];
      const dz = s.end[2] - s.start[2];
      s.len = Math.hypot(dx, dy, dz) || 1e-12;
      s.dir = [dx / s.len, dy / s.len, dz / s.len];
      s.totalW = Math.max(0, s.uMax - s.uMin);
      if (s.totalW > maxSegW) maxSegW = s.totalW;
      s.miterStart = null; // unit vector of neighbor pointing away from start node
      s.miterEnd = null;   // unit vector of neighbor pointing away from end node
    }

    // Automatic visual cross-section magnification for ultra-slender nanoscale wires
    // (active only when the larger minor bounding-box axis is < 3.5% of overall span;
    // Presets 1, 2, and 3 remain at exact 1x scale).
    const sortedSpans = [
      Math.max(0, rawMaxX - rawMinX),
      Math.max(0, rawMaxY - rawMinY),
      Math.max(0, rawMaxZ - rawMinZ)
    ].sort((a, b) => a - b);
    const spanLong = Math.max(sortedSpans[2], 1e-12);
    const minorMajor = sortedSpans[1];
    let transverseBoost = 1;
    if (minorMajor > 0 && minorMajor < spanLong * 0.035) {
      let rawBoost = (spanLong / 18) / minorMajor;
      if (segInfos.length > 1 && maxSegW > 0) {
        let minSep = Infinity;
        for (let i = 0; i < segInfos.length; i++) {
          const ai = segInfos[i];
          const amx = (ai.start[0] + ai.end[0]) * 0.5;
          const amy = (ai.start[1] + ai.end[1]) * 0.5;
          const amz = (ai.start[2] + ai.end[2]) * 0.5;
          for (let j = i + 1; j < segInfos.length; j++) {
            const bj = segInfos[j];
            const rx = (bj.start[0] + bj.end[0]) * 0.5 - amx;
            const ry = (bj.start[1] + bj.end[1]) * 0.5 - amy;
            const rz = (bj.start[2] + bj.end[2]) * 0.5 - amz;
            const along = rx * ai.dir[0] + ry * ai.dir[1] + rz * ai.dir[2];
            const perp = Math.hypot(
              rx - along * ai.dir[0],
              ry - along * ai.dir[1],
              rz - along * ai.dir[2]
            );
            if (perp > maxSegW * 0.5 && perp < minSep) minSep = perp;
          }
        }
        if (Number.isFinite(minSep)) {
          rawBoost = Math.min(rawBoost, (minSep * 0.72) / maxSegW);
        }
      }
      if (rawBoost >= 1.6) {
        transverseBoost = Math.round(rawBoost);
      }
    }

    function visPoint(px, py, pz, sInfo) {
      if (transverseBoost === 1 || !sInfo) return [px, py, pz];
      const rx = px - sInfo.start[0];
      const ry = py - sInfo.start[1];
      const rz = pz - sInfo.start[2];
      const along = rx * sInfo.dir[0] + ry * sInfo.dir[1] + rz * sInfo.dir[2];
      const ax = sInfo.start[0] + along * sInfo.dir[0];
      const ay = sInfo.start[1] + along * sInfo.dir[1];
      const az = sInfo.start[2] + along * sInfo.dir[2];
      return [
        ax + (px - ax) * transverseBoost,
        ay + (py - ay) * transverseBoost,
        az + (pz - az) * transverseBoost
      ];
    }

    for (const s of segInfos) {
      const midZ = (s.start[2] + s.end[2]) * 0.5;
      s.zTopVis = transverseBoost === 1 ? s.zTop : midZ + (s.zTop - midZ) * transverseBoost;
    }

    let minX = rawMinX, minY = rawMinY, minZ = rawMinZ;
    let maxX = rawMaxX, maxY = rawMaxY, maxZ = rawMaxZ;
    if (transverseBoost > 1) {
      minX = Infinity; minY = Infinity; minZ = Infinity;
      maxX = -Infinity; maxY = -Infinity; maxZ = -Infinity;
      for (let k = 0; k < fils.length; k++) {
        const f = fils[k];
        const sInfo = segMap.get(f.segment);
        const hw = f.width * 0.5 * transverseBoost;
        const hh = f.height * 0.5 * transverseBoost;
        const pad = Math.max(hw, hh);
        const vs = visPoint(f.start[0], f.start[1], f.start[2], sInfo);
        const ve = visPoint(f.end[0], f.end[1], f.end[2], sInfo);
        minX = Math.min(minX, vs[0] - pad, ve[0] - pad);
        maxX = Math.max(maxX, vs[0] + pad, ve[0] + pad);
        minY = Math.min(minY, vs[1] - pad, ve[1] - pad);
        maxY = Math.max(maxY, vs[1] + pad, ve[1] + pad);
        minZ = Math.min(minZ, vs[2] - pad, ve[2] - pad);
        maxZ = Math.max(maxZ, vs[2] + pad, ve[2] + pad);
      }
    }

    const cx = (minX + maxX) * 0.5;
    const cy = (minY + maxY) * 0.5;
    const cz = (minZ + maxZ) * 0.5;
    const spanXY = Math.max(maxX - minX, maxY - minY, 1e-12);
    const spanZ = Math.max(maxZ - minZ, 1e-12);
    const zBoost = state.zExaggerate ? 4.0 : 1.0;
    const span = Math.max(spanXY, spanZ * zBoost, 1e-12);
    const baseScale = (Math.min(W, H) * 0.68 * state.cam.zoom) / span;

    const cosY = Math.cos(state.cam.yaw), sinY = Math.sin(state.cam.yaw);
    const cosP = Math.cos(state.cam.pitch), sinP = Math.sin(state.cam.pitch);

    function project(wx, wy, wz) {
      const x0 = wx - cx;
      const y0 = wy - cy;
      const z0 = (wz - cz) * zBoost;
      // Turntable around Z axis, then tilt by pitch
      const rx = x0 * cosY - y0 * sinY;
      const ry = x0 * sinY + y0 * cosY;
      const sy = ry * sinP - z0 * cosP;
      const depth = ry * cosP + z0 * sinP;
      const persp = 1 + (depth / span) * 0.18;
      return {
        x: W * 0.5 + state.cam.panX + rx * baseScale * persp,
        y: H * 0.5 + state.cam.panY + sy * baseScale * persp,
        z: depth
      };
    }

    // Subtle ground reference grid (expanded laterally when viewing a 1-D wire)
    let gridMinX = minX, gridMaxX = maxX, gridMinY = minY, gridMaxY = maxY;
    if (transverseBoost > 1) {
      const halfGridX = Math.max((maxX - minX) * 0.5, spanLong * 0.14);
      const halfGridY = Math.max((maxY - minY) * 0.5, spanLong * 0.14);
      gridMinX = cx - halfGridX;
      gridMaxX = cx + halfGridX;
      gridMinY = cy - halfGridY;
      gridMaxY = cy + halfGridY;
    }
    ctx3d.strokeStyle = "rgba(35, 42, 54, 0.55)";
    ctx3d.lineWidth = 1;
    const gridN = 6;
    for (let g = 0; g <= gridN; g++) {
      const gx = gridMinX + ((gridMaxX - gridMinX) * g) / gridN;
      const a = project(gx, gridMinY, minZ), b = project(gx, gridMaxY, minZ);
      ctx3d.beginPath(); ctx3d.moveTo(a.x, a.y); ctx3d.lineTo(b.x, b.y); ctx3d.stroke();
      const gy = gridMinY + ((gridMaxY - gridMinY) * g) / gridN;
      const c = project(gridMinX, gy, minZ), d = project(gridMaxX, gy, minZ);
      ctx3d.beginPath(); ctx3d.moveTo(c.x, c.y); ctx3d.lineTo(d.x, d.y); ctx3d.stroke();
    }

    // Min/max |J| for colormap
    let jMin = Infinity, jMax = 0;
    for (let k = 0; k < jArr.length; k++) {
      const v = jArr[k];
      if (v < jMin) jMin = v;
      if (v > jMax) jMax = v;
    }
    if (!Number.isFinite(jMin)) jMin = 0;
    const spread = jMax - jMin;
    const normJ = (v) => {
      if (jMax <= 0) return 0;
      if (spread < jMax * 0.03) return 0.58; // near-uniform DC distribution
      return Math.pow((v - jMin) / spread, 0.78);
    };

    document.getElementById("wb-jmin").textContent = fmtDensity(jMin);
    document.getElementById("wb-jmax").textContent = fmtDensity(jMax);

    // Detect degree-2 orthogonal planar corners and record miter partner tangents
    const nodeTol = Math.max(rawSpanXY * 1e-6, 1e-11);
    const endpoints = [];
    for (const s of segInfos) {
      endpoints.push({ seg: s, atEnd: false, pt: s.start });
      endpoints.push({ seg: s, atEnd: true, pt: s.end });
    }
    const usedEp = new Uint8Array(endpoints.length);
    for (let i = 0; i < endpoints.length; i++) {
      if (usedEp[i]) continue;
      const cluster = [i];
      const pi = endpoints[i].pt;
      for (let j = i + 1; j < endpoints.length; j++) {
        if (usedEp[j]) continue;
        const pj = endpoints[j].pt;
        if (Math.hypot(pi[0] - pj[0], pi[1] - pj[1], pi[2] - pj[2]) <= nodeTol) {
          cluster.push(j);
        }
      }
      for (const idx of cluster) usedEp[idx] = 1;
      if (cluster.length !== 2) continue;
      const a = endpoints[cluster[0]];
      const b = endpoints[cluster[1]];
      if (a.seg === b.seg) continue;
      const planarA = Math.abs(a.seg.dir[2]) < 1e-3;
      const planarB = Math.abs(b.seg.dir[2]) < 1e-3;
      const maxW = Math.max(a.seg.totalW, b.seg.totalW, 1e-15);
      const sameW = Math.abs(a.seg.totalW - b.seg.totalW) <= 0.08 * maxW;
      const dot = a.seg.dir[0] * b.seg.dir[0] + a.seg.dir[1] * b.seg.dir[1] + a.seg.dir[2] * b.seg.dir[2];
      if (!planarA || !planarB || !sameW || Math.abs(dot) > 0.02) continue;
      // Tangent pointing away from the shared corner along the partner segment
      const awayB = b.atEnd ? [-b.seg.dir[0], -b.seg.dir[1], -b.seg.dir[2]] : b.seg.dir;
      const awayA = a.atEnd ? [-a.seg.dir[0], -a.seg.dir[1], -a.seg.dir[2]] : a.seg.dir;
      if (a.atEnd) a.seg.miterEnd = awayB;
      else a.seg.miterStart = awayB;
      if (b.atEnd) b.seg.miterEnd = awayA;
      else b.seg.miterStart = awayA;
    }

    // Build depth-sorted faces across all filaments (sub-sliced longitudinally for exact painter sort)
    const faces = [];
    const filCenters = new Array(fils.length);
    const SIDE_FACES = [
      [0, 4, 5, 1, 1.00],
      [3, 2, 6, 7, 0.74],
      [0, 3, 7, 4, 0.86],
      [1, 5, 6, 2, 0.88]
    ];

    for (let k = 0; k < fils.length; k++) {
      const f = fils[k];
      const sInfo = segMap.get(f.segment);
      const hw = f.width * 0.5;
      const hh = f.height * 0.5;
      const wx = f.width_dir[0] * hw, wy = f.width_dir[1] * hw, wz = f.width_dir[2] * hw;
      const hx = f.height_dir[0] * hh, hy = f.height_dir[1] * hh, hz = f.height_dir[2] * hh;
      const sx = f.start[0], sy = f.start[1], sz = f.start[2];
      const ex = f.end[0], ey = f.end[1], ez = f.end[2];

      const rawStart = [
        [sx - wx - hx, sy - wy - hy, sz - wz - hz],
        [sx + wx - hx, sy + wy - hy, sz + wz - hz],
        [sx + wx + hx, sy + wy + hy, sz + wz + hz],
        [sx - wx + hx, sy - wy + hy, sz - wz + hz]
      ];
      const rawEnd = [
        [ex - wx - hx, ey - wy - hy, ez - wz - hz],
        [ex + wx - hx, ey + wy - hy, ez + wz - hz],
        [ex + wx + hx, ey + wy + hy, ez + wz + hz],
        [ex - wx + hx, ey - wy + hy, ez - wz + hz]
      ];

      // Apply exact 45-degree miter plane shift at orthogonal planar corners:
      // Displacement into segment interior (u_away) is +((v - n) · m) * u_away,
      // where u_away = +d at start and u_away = -d at end.
      if (sInfo && sInfo.miterStart) {
        const n = sInfo.start, d = sInfo.dir, m = sInfo.miterStart;
        for (let ci = 0; ci < 4; ci++) {
          const v = rawStart[ci];
          const rDotM = (v[0] - n[0]) * m[0] + (v[1] - n[1]) * m[1] + (v[2] - n[2]) * m[2];
          const shift = Math.max(-sInfo.len * 0.48, Math.min(sInfo.len * 0.48, rDotM));
          rawStart[ci] = [v[0] + shift * d[0], v[1] + shift * d[1], v[2] + shift * d[2]];
        }
      }
      if (sInfo && sInfo.miterEnd) {
        const n = sInfo.end, d = sInfo.dir, m = sInfo.miterEnd;
        for (let ci = 0; ci < 4; ci++) {
          const v = rawEnd[ci];
          const rDotM = (v[0] - n[0]) * m[0] + (v[1] - n[1]) * m[1] + (v[2] - n[2]) * m[2];
          const shift = Math.max(-sInfo.len * 0.48, Math.min(sInfo.len * 0.48, -rDotM));
          rawEnd[ci] = [v[0] + shift * d[0], v[1] + shift * d[1], v[2] + shift * d[2]];
        }
      }

      if (transverseBoost > 1) {
        for (let ci = 0; ci < 4; ci++) {
          rawStart[ci] = visPoint(rawStart[ci][0], rawStart[ci][1], rawStart[ci][2], sInfo);
          rawEnd[ci] = visPoint(rawEnd[ci][0], rawEnd[ci][1], rawEnd[ci][2], sInfo);
        }
      }

      const vStart = visPoint(sx, sy, sz, sInfo);
      const vEnd = visPoint(ex, ey, ez, sInfo);
      const pStart = project(vStart[0], vStart[1], vStart[2]);
      const pEnd = project(vEnd[0], vEnd[1], vEnd[2]);
      filCenters[k] = {
        x: (pStart.x + pEnd.x) * 0.5,
        y: (pStart.y + pEnd.y) * 0.5,
        z: (pStart.z + pEnd.z) * 0.5,
        pStart,
        pEnd
      };

      const tColor = normJ(jArr[k]);
      const filLen = Math.hypot(ex - sx, ey - sy, ez - sz);
      const visFilW = f.width * transverseBoost;
      const nSub = fils.length > 450
        ? 1
        : Math.min(8, Math.max(1, Math.ceil(filLen / Math.max(visFilW * 3.0, spanXY * 0.14))));

      let prevRing = rawStart.map((v) => project(v[0], v[1], v[2]));
      if (!(sInfo && sInfo.miterStart)) {
        const [c0, c1, c2, c3] = prevRing;
        faces.push({
          k, c0, c1, c2, c3,
          z: (c0.z + c1.z + c2.z + c3.z) * 0.25,
          fill: sampleColormap(tColor, 0.96),
          hot: tColor > 0.72
        });
      }

      for (let s = 1; s <= nSub; s++) {
        const u = s / nSub;
        const nextRing = s === nSub
          ? rawEnd.map((v) => project(v[0], v[1], v[2]))
          : [0, 1, 2, 3].map((ci) =>
              project(
                rawStart[ci][0] + (rawEnd[ci][0] - rawStart[ci][0]) * u,
                rawStart[ci][1] + (rawEnd[ci][1] - rawStart[ci][1]) * u,
                rawStart[ci][2] + (rawEnd[ci][2] - rawStart[ci][2]) * u
              )
            );
        const ring8 = [
          prevRing[0], prevRing[1], prevRing[2], prevRing[3],
          nextRing[0], nextRing[1], nextRing[2], nextRing[3]
        ];
        for (let fi = 0; fi < 4; fi++) {
          const [i0, i1, i2, i3, shade] = SIDE_FACES[fi];
          const c0 = ring8[i0], c1 = ring8[i1], c2 = ring8[i2], c3 = ring8[i3];
          faces.push({
            k, c0, c1, c2, c3,
            z: (c0.z + c1.z + c2.z + c3.z) * 0.25,
            fill: sampleColormap(tColor, shade),
            hot: tColor > 0.72
          });
        }
        prevRing = nextRing;
      }

      if (!(sInfo && sInfo.miterEnd)) {
        const [c4, c5, c6, c7] = prevRing;
        faces.push({
          k, c0: c4, c1: c7, c2: c6, c3: c5,
          z: (c4.z + c7.z + c6.z + c5.z) * 0.25,
          fill: sampleColormap(tColor, 0.96),
          hot: tColor > 0.72
        });
      }
    }

    faces.sort((a, b) => a.z - b.z);
    state.projectedQuads = filCenters;

    ctx3d.lineJoin = "round";
    for (let i = 0; i < faces.length; i++) {
      const q = faces[i];
      ctx3d.beginPath();
      ctx3d.moveTo(q.c0.x, q.c0.y);
      ctx3d.lineTo(q.c1.x, q.c1.y);
      ctx3d.lineTo(q.c2.x, q.c2.y);
      ctx3d.lineTo(q.c3.x, q.c3.y);
      ctx3d.closePath();
      ctx3d.fillStyle = q.fill;
      ctx3d.fill();
      if (q.k === state.hoverFil) {
        ctx3d.strokeStyle = "#c6cdd6";
        ctx3d.lineWidth = 1.4;
        ctx3d.stroke();
      } else {
        ctx3d.strokeStyle = q.hot ? "rgba(255, 200, 110, 0.28)" : "rgba(11, 14, 19, 0.42)";
        ctx3d.lineWidth = 0.55;
        ctx3d.stroke();
      }
    }

    // Draw .hole cutout outline on Slotted Ground Plane preset
    if (state.holeRectMeters) {
      const h = state.holeRectMeters;
      const hc = [
        project(h.x1, h.y1, h.z),
        project(h.x2, h.y1, h.z),
        project(h.x2, h.y2, h.z),
        project(h.x1, h.y2, h.z)
      ];
      ctx3d.save();
      ctx3d.strokeStyle = "#ff4d4d";
      ctx3d.lineWidth = 1.6;
      ctx3d.setLineDash([5, 4]);
      ctx3d.beginPath();
      ctx3d.moveTo(hc[0].x, hc[0].y);
      for (let i = 1; i < 4; i++) ctx3d.lineTo(hc[i].x, hc[i].y);
      ctx3d.closePath();
      ctx3d.stroke();
      ctx3d.setLineDash([]);

      // Position .hole SLOT pill cleanly at the center of the unobstructed dark slot opening
      // (between the overhead y = 1.5 mm trace crossing and the y = y2 return-current neck)
      const hxMid = (h.x1 + h.x2) * 0.5;
      const yOpen0 = h.y2 > 3.2e-3 ? Math.min(h.y2 * 0.45, 1.95e-3) : h.y1;
      const yOpen1 = h.y2 > 3.2e-3 ? Math.max(yOpen0 + 0.5e-3, h.y2 - 0.45e-3) : h.y2;
      const hyMid = (yOpen0 + yOpen1) * 0.5;
      const pCenter = project(hxMid, hyMid, h.z);
      const pOpen0 = project(hxMid, yOpen0, h.z);
      const pOpen1 = project(hxMid, yOpen1, h.z);
      const axisDx = pOpen1.x - pOpen0.x;
      const axisDy = pOpen1.y - pOpen0.y;
      const axisLen = Math.hypot(axisDx, axisDy);

      const slotLabel = ".hole SLOT";
      ctx3d.font = "600 10px ui-monospace, SFMono-Regular, Menlo, monospace";
      const pillW = Math.ceil(ctx3d.measureText(slotLabel).width) + 10;
      const pillH = 14;
      let rot = 0;
      if (axisLen >= pillW + 4) {
        rot = Math.atan2(axisDy, axisDx);
        if (rot > Math.PI * 0.5) rot -= Math.PI;
        else if (rot < -Math.PI * 0.5) rot += Math.PI;
      }

      ctx3d.translate(pCenter.x, pCenter.y);
      if (rot !== 0) ctx3d.rotate(rot);
      ctx3d.fillStyle = "rgba(11, 14, 19, 0.94)";
      ctx3d.strokeStyle = "rgba(255, 77, 77, 0.65)";
      ctx3d.lineWidth = 1;
      ctx3d.fillRect(-pillW * 0.5, -pillH * 0.5, pillW, pillH);
      ctx3d.strokeRect(-pillW * 0.5, -pillH * 0.5, pillW, pillH);
      ctx3d.fillStyle = "#ff4d4d";
      ctx3d.textAlign = "center";
      ctx3d.textBaseline = "middle";
      ctx3d.fillText(slotLabel, 0, 0.5);
      ctx3d.restore();
    }

    // Clean instantaneous current flow vectors: 1 arrow per multi-filament conductor segment
    // (or decimated grid arrows on ground-plane meshes where each cell is its own segment)
    if (state.showFlow && jMax > 0) {
      const planeStride = segInfos.length > 40 ? 4 : 1;
      ctx3d.save();
      ctx3d.strokeStyle = "rgba(198, 205, 214, 0.92)";
      ctx3d.lineWidth = 1.4;
      for (let si = 0; si < segInfos.length; si += planeStride) {
        const s = segInfos[si];
        let iSum = 0;
        let peakSegJ = 0;
        for (const fk of s.filIds) {
          iSum += iReArr[fk];
          if (jArr[fk] > peakSegJ) peakSegJ = jArr[fk];
        }
        if (peakSegJ < jMax * 0.12) continue;
        const zLift = s.zTopVis + Math.max(spanZ * (transverseBoost > 1 ? 0.08 : 0.04), 1e-9);
        const pA = project(s.start[0], s.start[1], zLift);
        const pB = project(s.end[0], s.end[1], zLift);
        const forward = iSum >= 0;
        const a = forward ? pA : pB;
        const b = forward ? pB : pA;
        const dx = b.x - a.x, dy = b.y - a.y;
        const segLen = Math.hypot(dx, dy);
        if (segLen < 16) continue;
        const ux = dx / segLen, uy = dy / segLen;
        const mx = (a.x + b.x) * 0.5, my = (a.y + b.y) * 0.5;
        const halfShaft = Math.min(8, segLen * 0.18);
        const tipX = mx + ux * halfShaft, tipY = my + uy * halfShaft;
        const tailX = mx - ux * halfShaft, tailY = my - uy * halfShaft;
        ctx3d.beginPath();
        ctx3d.moveTo(tailX, tailY);
        ctx3d.lineTo(tipX, tipY);
        ctx3d.moveTo(tipX - ux * 5.0 - uy * 3.0, tipY - uy * 5.0 + ux * 3.0);
        ctx3d.lineTo(tipX, tipY);
        ctx3d.lineTo(tipX - ux * 5.0 + uy * 3.0, tipY - uy * 5.0 - ux * 3.0);
        ctx3d.stroke();
      }
      ctx3d.restore();
    }

    // Subtle HUD annotation when automatic transverse magnification is active
    if (transverseBoost > 1) {
      ctx3d.save();
      ctx3d.font = "600 10.5px ui-monospace, SFMono-Regular, Menlo, monospace";
      const pfx = "TRANSVERSE ";
      const mag = `\u00d7${transverseBoost}`;
      const sfx = " FOR LEGIBILITY";
      const wPfx = ctx3d.measureText(pfx).width;
      const wMag = ctx3d.measureText(mag).width;
      const wSfx = ctx3d.measureText(sfx).width;
      const boxW = Math.ceil(wPfx + wMag + wSfx + 16);
      const boxH = 20;
      const bx = 9;
      const by = Math.max(42, H - 56);
      ctx3d.fillStyle = "rgba(16, 20, 27, 0.92)";
      ctx3d.strokeStyle = "#232a36";
      ctx3d.lineWidth = 1;
      ctx3d.fillRect(bx, by, boxW, boxH);
      ctx3d.strokeRect(bx, by, boxW, boxH);
      ctx3d.textBaseline = "middle";
      ctx3d.textAlign = "left";
      const ty = by + boxH * 0.5 + 0.5;
      ctx3d.fillStyle = "#8d97a5";
      ctx3d.fillText(pfx, bx + 8, ty);
      ctx3d.fillStyle = "#3ee0e8";
      ctx3d.fillText(mag, bx + 8 + wPfx, ty);
      ctx3d.fillStyle = "#8d97a5";
      ctx3d.fillText(sfx, bx + 8 + wPfx + wMag, ty);
      ctx3d.restore();
    }
  }

  // ---- VNA Multi-Trace Bode & Reference Plot -------------------------------

  const canvasVna = document.getElementById("wb-canvas-vna");
  const ctxVna = canvasVna.getContext("2d");

  function drawVna() {
    const { w: W, h: H } = prepHiDpi(canvasVna, ctxVna);
    ctxVna.fillStyle = "#0b0e13";
    ctxVna.fillRect(0, 0, W, H);

    const p = state.lastPayload;
    if (!p || p.by_frequency.length < 2) return;
    const freqs = p.frequencies_hz;
    const logMin = Math.log10(Math.max(1, freqs[0]));
    const logMax = Math.log10(Math.max(10, freqs[freqs.length - 1]));

    const padL = 58, padR = 50, padT = 22, padB = 26, gapY = 24;
    const pw = W - padL - padR;
    const ph = (H - padT - padB - gapY) * 0.5;
    const yTop1 = padT;
    const yTop2 = padT + ph + gapY;

    const xOf = (f) => padL + ((Math.log10(Math.max(1, f)) - logMin) / (logMax - logMin || 1)) * pw;

    const metrics = p.by_frequency.map((_, idx) => extractMetricsAt(p, idx));
    const lVals = metrics.map((m) => m.l11 * 1e9); // nH
    const rVals = metrics.map((m) => m.r11 * 1e3); // mOhm

    function paddedBounds(arr, extraVals) {
      const all = extraVals ? arr.concat(extraVals) : arr.slice();
      let lo = Math.min(...all), hi = Math.max(...all);
      const mag = Math.max(Math.abs(lo), Math.abs(hi), 1e-9);
      const span = Math.max((hi - lo) * 1.18, mag * 0.14);
      const mid = (lo + hi) * 0.5;
      return [Math.max(0, mid - span * 0.5), mid + span * 0.5];
    }

    function drawFrame(y0, title, titleColor, rightTitle, rightColor) {
      ctxVna.strokeStyle = "#232a36";
      ctxVna.lineWidth = 1;
      for (let g = 0; g <= 3; g++) {
        const gy = y0 + (ph * g) / 3;
        ctxVna.beginPath(); ctxVna.moveTo(padL, gy); ctxVna.lineTo(padL + pw, gy); ctxVna.stroke();
      }
      for (let d = Math.ceil(logMin); d <= Math.floor(logMax); d++) {
        const gx = xOf(10 ** d);
        ctxVna.beginPath(); ctxVna.moveTo(gx, y0); ctxVna.lineTo(gx, y0 + ph); ctxVna.stroke();
      }
      ctxVna.strokeStyle = "#232a36";
      ctxVna.strokeRect(padL, y0, pw, ph);
      ctxVna.font = "600 11px ui-monospace, SFMono-Regular, Menlo, monospace";
      ctxVna.fillStyle = titleColor;
      ctxVna.textAlign = "left";
      ctxVna.fillText(title, padL, y0 - 6);
      if (rightTitle) {
        ctxVna.fillStyle = rightColor;
        ctxVna.textAlign = "right";
        ctxVna.fillText(rightTitle, padL + pw, y0 - 6);
      }
    }

    function drawTicks(y0, lo, hi, side, color) {
      ctxVna.font = "10.5px ui-monospace, SFMono-Regular, Menlo, monospace";
      ctxVna.fillStyle = color;
      ctxVna.textAlign = side === "left" ? "right" : "left";
      for (let g = 0; g <= 2; g++) {
        const v = hi - ((hi - lo) * g) / 2;
        const gy = y0 + (ph * g) / 2 + 3.5;
        const txt = Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 10 ? v.toFixed(1) : v.toFixed(2);
        ctxVna.fillText(txt, side === "left" ? padL - 6 : padL + pw + 6, gy);
      }
    }

    function plotLine(y0, vals, lo, hi, color, dashed) {
      ctxVna.save();
      ctxVna.strokeStyle = color;
      ctxVna.lineWidth = 2.1;
      if (dashed) ctxVna.setLineDash([5, 4]);
      ctxVna.beginPath();
      for (let i = 0; i < freqs.length; i++) {
        const px = xOf(freqs[i]);
        const py = y0 + ph - ((vals[i] - lo) / (hi - lo || 1)) * ph;
        if (i === 0) ctxVna.moveTo(px, py);
        else ctxVna.lineTo(px, py);
      }
      ctxVna.stroke();
      ctxVna.restore();
    }

    // Top panel: preset-specific inductance / Q / mutual coupling
    if (state.preset === "spiral") {
      const ghNh = state.greenhouseH ? state.greenhouseH * 1e9 : null;
      const [lLo, lHi] = paddedBounds(lVals, ghNh ? [ghNh] : null);
      const qVals = metrics.map((m) => m.q11);
      const [qLo, qHi] = [0, Math.max(5, Math.max(...qVals) * 1.15)];
      drawFrame(yTop1, W < 420 ? "L(f) nH [dashed: DC ref]" : "L(f) nH  [dashed: DC Greenhouse]", "#3ee0e8", "Q(f)", "#ffa028");
      drawTicks(yTop1, lLo, lHi, "left", "#8d97a5");
      drawTicks(yTop1, qLo, qHi, "right", "#ffa028");
      if (ghNh !== null) {
        plotLine(yTop1, freqs.map(() => ghNh), lLo, lHi, "rgba(62, 224, 232, 0.55)", true);
      }
      plotLine(yTop1, lVals, lLo, lHi, "#3ee0e8", false);
      plotLine(yTop1, qVals, qLo, qHi, "#ffa028", false);
      // Mark Q_peak
      let iPeak = 0;
      for (let i = 1; i < qVals.length; i++) if (qVals[i] > qVals[iPeak]) iPeak = i;
      const qx = xOf(freqs[iPeak]);
      const qy = yTop1 + ph - ((qVals[iPeak] - qLo) / (qHi - qLo || 1)) * ph;
      ctxVna.fillStyle = "#ffa028";
      ctxVna.beginPath(); ctxVna.arc(qx, qy, 3.6, 0, Math.PI * 2); ctxVna.fill();
    } else if (state.preset === "busbar" && p.ports.length >= 2) {
      const mVals = metrics.map((m) => m.m12 * 1e9);
      const dVals = metrics.map((m) => m.lDiff * 1e9);
      const [lLo, lHi] = paddedBounds(lVals, mVals.concat(dVals));
      drawFrame(yTop1, W < 420 ? "L₁₁ · M₁₂ · L_d, nH" : "L₁₁ (cyan) · M₁₂ (orange) · L_diff (dashed), nH", "#3ee0e8", `k = ${metrics[state.freqIdx].k.toFixed(3)}`, "#ffa028");
      drawTicks(yTop1, lLo, lHi, "left", "#8d97a5");
      plotLine(yTop1, dVals, lLo, lHi, "#c6cdd6", true);
      plotLine(yTop1, lVals, lLo, lHi, "#3ee0e8", false);
      plotLine(yTop1, mVals, lLo, lHi, "#ffa028", false);
    } else if (state.preset === "plane") {
      const other = state.plane.slotted ? state.planeGhost.solid : state.planeGhost.slotted;
      const otherVals = other ? other.by_frequency.map((_, idx) => extractMetricsAt(other, idx).l11 * 1e9) : null;
      const [lLo, lHi] = paddedBounds(lVals, otherVals);
      const rightLab = other ? (state.plane.slotted ? "dashed: Solid GND" : "dashed: Slotted .hole") : "";
      drawFrame(yTop1, "L_loop(f), nH", "#3ee0e8", rightLab, "#ffa028");
      drawTicks(yTop1, lLo, lHi, "left", "#8d97a5");
      if (otherVals) plotLine(yTop1, otherVals, lLo, lHi, "rgba(255, 160, 40, 0.72)", true);
      plotLine(yTop1, lVals, lLo, lHi, "#3ee0e8", false);
    } else {
      const usePh = Math.max(...lVals) < 0.25;
      const scaledL = usePh ? lVals.map((v) => v * 1e3) : lVals;
      const [lLo, lHi] = paddedBounds(scaledL);
      drawFrame(yTop1, `L(f), ${usePh ? "pH" : "nH"}`, "#3ee0e8");
      drawTicks(yTop1, lLo, lHi, "left", "#8d97a5");
      plotLine(yTop1, scaledL, lLo, lHi, "#3ee0e8", false);
    }

    // Bottom panel: AC resistance R(f)
    const useOhm = Math.max(...rVals) >= 1500;
    const scaledR = useOhm ? rVals.map((v) => v * 1e-3) : rVals;
    let ghostR = null;
    if (state.preset === "nanoscale") {
      const other = state.nanoscale.size_effects ? state.nanoGhost.bulk : state.nanoGhost.sized;
      if (other) {
        ghostR = other.by_frequency.map((_, idx) => {
          const rv = extractMetricsAt(other, idx).r11 * 1e3;
          return useOhm ? rv * 1e-3 : rv;
        });
      }
    }
    const [rLo, rHi] = paddedBounds(scaledR, ghostR);
    const rRatio = metrics[state.freqIdx].r11 / Math.max(1e-15, metrics[0].r11);
    const rRight = ghostR
      ? (state.nanoscale.size_effects ? "dashed: bulk σ" : "dashed: size-effect σ")
      : `R/R_lf = ${rRatio.toFixed(2)}×`;
    drawFrame(yTop2, `R(f), ${useOhm ? "Ω" : "mΩ"}`, "#ffa028", rRight, "#8d97a5");
    drawTicks(yTop2, rLo, rHi, "left", "#8d97a5");
    if (ghostR) plotLine(yTop2, ghostR, rLo, rHi, "rgba(62, 224, 232, 0.65)", true);
    plotLine(yTop2, scaledR, rLo, rHi, "#ffa028", false);

    // X-axis decade frequency labels
    ctxVna.font = "10.5px ui-monospace, SFMono-Regular, Menlo, monospace";
    ctxVna.fillStyle = "#8d97a5";
    ctxVna.textAlign = "center";
    const DEC_LABELS = { 5: "100k", 6: "1M", 7: "10M", 8: "100M", 9: "1G", 10: "10G" };
    for (let d = Math.ceil(logMin); d <= Math.floor(logMax); d++) {
      ctxVna.fillText(DEC_LABELS[d] || `1e${d}`, xOf(10 ** d), H - 7);
    }

    // Active frequency cursor line
    const cx = xOf(freqs[state.freqIdx]);
    ctxVna.save();
    ctxVna.strokeStyle = "rgba(255, 160, 40, 0.85)";
    ctxVna.lineWidth = 1.4;
    ctxVna.beginPath();
    ctxVna.moveTo(cx, yTop1);
    ctxVna.lineTo(cx, yTop2 + ph);
    ctxVna.stroke();
    ctxVna.restore();
  }

  // ---- 2-D Cross-Section |J(u, z)| Heatmap ---------------------------------

  const canvasXsec = document.getElementById("wb-canvas-xsec");
  const ctxXsec = canvasXsec.getContext("2d");

  function drawCrossSection() {
    const { w: W, h: H } = prepHiDpi(canvasXsec, ctxXsec);
    ctxXsec.fillStyle = "#0b0e13";
    ctxXsec.fillRect(0, 0, W, H);

    const p = state.lastPayload;
    if (!p || !p.filaments.length || !p.by_frequency.length) return;
    const fils = p.filaments;
    const frame = p.by_frequency[state.freqIdx];
    const jArr = frame.j_abs;

    // Select representative segment(s) for cross-section inspection:
    // - Busbar: all segments sharing segment 0's direction (shows both coupled bars side by side!)
    // - Plane: the signal trace segment (highest z centroid)
    // - Spiral: parallel horizontal turns crossing x ≈ 0 so inner vs outer turn proximity crowding is visible!
    // - Nanoscale / Custom: segment 0
    let indices = [];
    if (state.preset === "busbar") {
      for (let k = 0; k < fils.length; k++) indices.push(k);
    } else if (state.preset === "plane") {
      let bestSeg = 0, bestZ = -Infinity;
      for (let k = 0; k < fils.length; k++) {
        const zc = (fils[k].start[2] + fils[k].end[2]) * 0.5;
        const dz = Math.abs(fils[k].end[2] - fils[k].start[2]);
        if (dz < 1e-7 && zc > bestZ) { bestZ = zc; bestSeg = fils[k].segment; }
      }
      for (let k = 0; k < fils.length; k++) if (fils[k].segment === bestSeg) indices.push(k);
    } else if (state.preset === "spiral") {
      // Pick segments running parallel to Y (|dy| > |dx|) on the +X or -X sides
      for (let k = 0; k < fils.length; k++) {
        const f = fils[k];
        const dx = Math.abs(f.end[0] - f.start[0]);
        const dy = Math.abs(f.end[1] - f.start[1]);
        if (dy > dx && (f.start[0] + f.end[0]) * 0.5 > 0) indices.push(k);
      }
      if (!indices.length) for (let k = 0; k < fils.length; k++) if (fils[k].segment === 0) indices.push(k);
    } else {
      for (let k = 0; k < fils.length; k++) if (fils[k].segment === 0) indices.push(k);
    }
    if (!indices.length) indices = [0];

    const ref = fils[indices[0]];
    const ux = ref.width_dir[0], uy = ref.width_dir[1], uz = ref.width_dir[2];
    const vx = ref.height_dir[0], vy = ref.height_dir[1], vz = ref.height_dir[2];

    const cells = [];
    let uMin = Infinity, uMax = -Infinity, vMin = Infinity, vMax = -Infinity;
    let jMin = Infinity, jMax = 0;
    for (const k of indices) {
      const f = fils[k];
      const mx = (f.start[0] + f.end[0]) * 0.5;
      const my = (f.start[1] + f.end[1]) * 0.5;
      const mz = (f.start[2] + f.end[2]) * 0.5;
      const u = mx * ux + my * uy + mz * uz;
      const v = mx * vx + my * vy + mz * vz;
      uMin = Math.min(uMin, u - f.width * 0.5);
      uMax = Math.max(uMax, u + f.width * 0.5);
      vMin = Math.min(vMin, v - f.height * 0.5);
      vMax = Math.max(vMax, v + f.height * 0.5);
      jMin = Math.min(jMin, jArr[k]);
      jMax = Math.max(jMax, jArr[k]);
      cells.push({ k, u, v, w: f.width, h: f.height, j: jArr[k] });
    }

    const padX = 24, padY = 22;
    const availW = W - 2 * padX;
    const availH = H - 2 * padY - 12;
    const spanU = Math.max(uMax - uMin, 1e-12);
    const spanV = Math.max(vMax - vMin, 1e-12);
    // Independent axis scaling when aspect ratio > 6:1 so ultra-thin PCB/IC layers fill the scope cleanly
    const aspect = spanU / spanV;
    const scU = aspect > 6 ? availW / spanU : Math.min(availW / spanU, availH / spanV);
    const scV = aspect > 6 ? Math.min(availH / spanV, scU * Math.min(aspect * 0.42, 14)) : scU;
    const ox = (W - spanU * scU) * 0.5;
    const oy = (H - 12 - spanV * scV) * 0.5;

    const spread = jMax - jMin;
    for (const c of cells) {
      const t = jMax <= 0 ? 0 : spread < jMax * 0.03 ? 0.58 : Math.pow((c.j - jMin) / spread, 0.78);
      const x = ox + (c.u - c.w * 0.5 - uMin) * scU;
      const y = oy + (vMax - (c.v + c.h * 0.5)) * scV;
      const rw = Math.max(1.5, c.w * scU);
      const rh = Math.max(1.5, c.h * scV);
      ctxXsec.fillStyle = sampleColormap(t, 1.0);
      ctxXsec.fillRect(x, y, rw, rh);
      ctxXsec.strokeStyle = "rgba(11, 14, 19, 0.75)";
      ctxXsec.lineWidth = 0.85;
      ctxXsec.strokeRect(x, y, rw, rh);
    }

    const delta = frame.frequency_hz > 0
      ? 1 / Math.sqrt(Math.PI * frame.frequency_hz * MU0 * state.effectiveSigma)
      : Infinity;
    const crowdRatio = jMin > 0 ? jMax / jMin : 1;
    document.getElementById("wb-xsec-meta").textContent =
      `${cells.length} cells · J_max/J_min = ${crowdRatio.toFixed(2)}× · δ = ${Number.isFinite(delta) ? fmtLength(delta) : "∞"}`;

    const spanLabel = `span ${fmtLength(spanU)} \u00d7 ${fmtLength(spanV)}`;
    ctxXsec.fillStyle = "#8d97a5";
    ctxXsec.font = "10.5px ui-monospace, SFMono-Regular, Menlo, monospace";
    ctxXsec.textAlign = "left";
    ctxXsec.fillText(spanLabel, 12, H - 7);
    if (Number.isFinite(delta) && delta * scU >= 4 && delta < spanU * 1.5) {
      const rightX = W - 18;
      const deltaLabel = `\u03b4 = ${fmtLength(delta)}`;
      const spanW = ctxXsec.measureText(spanLabel).width;
      const labelW = ctxXsec.measureText(deltaLabel).width;
      const maxBracketW = Math.min(availW * 0.36, rightX - (12 + spanW + 14 + labelW + 8));
      const barPx = Math.max(6, Math.min(maxBracketW, delta * scU));
      if (maxBracketW >= 6) {
        const bx = rightX - barPx;
        const by = H - 8;
        ctxXsec.strokeStyle = "#3ee0e8";
        ctxXsec.lineWidth = 1.6;
        ctxXsec.beginPath();
        ctxXsec.moveTo(bx, by - 3.5);
        ctxXsec.lineTo(bx, by);
        ctxXsec.lineTo(rightX, by);
        ctxXsec.lineTo(rightX, by - 3.5);
        ctxXsec.stroke();
        ctxXsec.fillStyle = "#3ee0e8";
        ctxXsec.textAlign = "right";
        ctxXsec.fillText(deltaLabel, bx - 7, H - 7);
      }
    }
  }

  function updateAllViews() {
    updateTelemetry();
    draw3d();
    drawVna();
    drawCrossSection();
  }

  // ---- Event Wiring --------------------------------------------------------

  // Preset tabs
  document.querySelectorAll(".wb-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".wb-tab").forEach((t) => {
        t.classList.remove("is-active");
        t.setAttribute("aria-selected", "false");
      });
      tab.classList.add("is-active");
      tab.setAttribute("aria-selected", "true");
      state.preset = tab.dataset.preset;
      if (exportDrawer) exportDrawer.open = state.preset === "custom";
      renderControls();
      scheduleSolve(true);
    });
  });

  // Activate initial tab if ?preset= was passed
  document.querySelectorAll(".wb-tab").forEach((t) => {
    const on = t.dataset.preset === state.preset;
    t.classList.toggle("is-active", on);
    t.setAttribute("aria-selected", on ? "true" : "false");
  });

  // Frequency slider
  const freqInput = document.getElementById("wb-freq-idx");
  freqInput.addEventListener("input", () => {
    state.freqIdx = Number(freqInput.value);
    updateAllViews();
  });

  // Scrub frequency directly on VNA canvas
  let scrubbingVna = false;
  function vnaPointerToFreq(ev) {
    const p = state.lastPayload;
    if (!p || p.frequencies_hz.length < 2) return;
    const rect = canvasVna.getBoundingClientRect();
    const padL = 58, padR = 50;
    const u = Math.max(0, Math.min(1, (ev.clientX - rect.left - padL) / Math.max(1, rect.width - padL - padR)));
    const freqs = p.frequencies_hz;
    const logMin = Math.log10(Math.max(1, freqs[0]));
    const logMax = Math.log10(Math.max(10, freqs[freqs.length - 1]));
    const targetLog = logMin + u * (logMax - logMin);
    let best = 0, bestDist = Infinity;
    for (let i = 0; i < freqs.length; i++) {
      const d = Math.abs(Math.log10(Math.max(1, freqs[i])) - targetLog);
      if (d < bestDist) { bestDist = d; best = i; }
    }
    if (best !== state.freqIdx) {
      state.freqIdx = best;
      freqInput.value = String(best);
      updateAllViews();
    }
  }
  canvasVna.addEventListener("pointerdown", (ev) => {
    scrubbingVna = true;
    canvasVna.setPointerCapture(ev.pointerId);
    vnaPointerToFreq(ev);
  });
  canvasVna.addEventListener("pointermove", (ev) => {
    if (scrubbingVna) vnaPointerToFreq(ev);
  });
  canvasVna.addEventListener("pointerup", () => { scrubbingVna = false; });

  // 3-D camera orbit, zoom & hover
  let dragging3d = false, dragLastX = 0, dragLastY = 0;
  canvas3d.addEventListener("pointerdown", (ev) => {
    dragging3d = true;
    dragLastX = ev.clientX;
    dragLastY = ev.clientY;
    canvas3d.setPointerCapture(ev.pointerId);
  });
  canvas3d.addEventListener("pointermove", (ev) => {
    const rect = canvas3d.getBoundingClientRect();
    if (dragging3d) {
      const dx = ev.clientX - dragLastX;
      const dy = ev.clientY - dragLastY;
      dragLastX = ev.clientX;
      dragLastY = ev.clientY;
      if (ev.shiftKey) {
        state.cam.panX += dx;
        state.cam.panY += dy;
      } else {
        state.cam.yaw += dx * 0.011;
        state.cam.pitch = Math.max(-1.48, Math.min(1.48, state.cam.pitch + dy * 0.011));
      }
      draw3d();
      return;
    }
    // Hover hit-test against projected filament centers
    const p = state.lastPayload;
    if (!p || !state.projectedQuads.length) return;
    const mx = ev.clientX - rect.left;
    const my = ev.clientY - rect.top;
    let bestK = -1, bestD2 = 324; // 18px radius
    for (let k = 0; k < state.projectedQuads.length; k++) {
      const fc = state.projectedQuads[k];
      if (!fc) continue;
      const d2 = (fc.x - mx) ** 2 + (fc.y - my) ** 2;
      if (d2 < bestD2) { bestD2 = d2; bestK = k; }
    }
    if (bestK !== state.hoverFil) {
      state.hoverFil = bestK;
      const hud = document.getElementById("wb-hud");
      if (bestK >= 0) {
        const frame = p.by_frequency[state.freqIdx];
        const iMag = Math.hypot(frame.i_re[bestK], frame.i_im[bestK]);
        hud.textContent =
          `fil #${bestK} · seg #${p.filaments[bestK].segment} · |J| = ${fmtDensity(frame.j_abs[bestK])} · |I| = ${(iMag * 1e3).toFixed(2)} mA · P = ${(frame.power_w[bestK] * 1e3).toFixed(3)} mW`;
      } else {
        hud.textContent = "Drag to orbit · Scroll to zoom · Hover filament to inspect";
      }
      draw3d();
    }
  });
  canvas3d.addEventListener("pointerup", () => { dragging3d = false; });
  canvas3d.addEventListener("wheel", (ev) => {
    ev.preventDefault();
    const factor = ev.deltaY < 0 ? 1.12 : 0.89;
    state.cam.zoom = Math.max(0.35, Math.min(5.0, state.cam.zoom * factor));
    draw3d();
  }, { passive: false });

  document.querySelectorAll("[data-cam]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.dataset.cam;
      state.cam.panX = 0;
      state.cam.panY = 0;
      state.cam.zoom = 1.0;
      if (mode === "iso") { state.cam.yaw = -0.68; state.cam.pitch = 0.56; }
      else if (mode === "top") { state.cam.yaw = 0; state.cam.pitch = 1.55; }
      else if (mode === "side") { state.cam.yaw = 0; state.cam.pitch = 0.04; }
      else if (mode === "cross") { state.cam.yaw = -Math.PI * 0.5; state.cam.pitch = 0.05; }
      draw3d();
    });
  });

  const zBtn = document.getElementById("wb-zscale-btn");
  zBtn.addEventListener("click", () => {
    state.zExaggerate = !state.zExaggerate;
    zBtn.classList.toggle("is-on", state.zExaggerate);
    draw3d();
  });

  const arrowsBtn = document.getElementById("wb-arrows-btn");
  arrowsBtn.addEventListener("click", () => {
    state.showFlow = !state.showFlow;
    arrowsBtn.classList.toggle("is-on", state.showFlow);
    draw3d();
  });

  // Output preview tabs + 1-click copy & downloads
  document.querySelectorAll("[data-out]").forEach((btn) => {
    btn.addEventListener("click", () => setOutTab(btn.dataset.out));
  });

  document.getElementById("wb-copy-btn").addEventListener("click", async () => {
    const btn = document.getElementById("wb-copy-btn");
    try {
      await navigator.clipboard.writeText(codeArea.value);
      btn.textContent = "Copied";
      setTimeout(() => { btn.textContent = "Copy active"; }, 1200);
    } catch (_) {
      codeArea.select();
    }
  });

  function downloadBlob(filename, text, mime) {
    const blob = new Blob([text], { type: mime || "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 500);
  }

  document.getElementById("wb-dl-spice").addEventListener("click", () => {
    const p = state.lastPayload;
    if (!p) return;
    downloadBlob(`${state.preset}.cir`, p.by_frequency[state.freqIdx].spice_subckt);
  });
  document.getElementById("wb-dl-inp").addEventListener("click", () => {
    downloadBlob(`${state.preset}.inp`, state.activeDeck || codeArea.value);
  });
  document.getElementById("wb-dl-json").addEventListener("click", () => {
    const p = state.lastPayload;
    if (!p) return;
    downloadBlob(`${state.preset}.json`, JSON.stringify(p.cli_json, null, 2), "application/json");
  });

  // Custom deck editing, Ctrl/Cmd+Enter & drag-and-drop
  const compatChk = document.getElementById("wb-compat-chk");
  compatChk.addEventListener("change", () => {
    state.fasthenryCompat = compatChk.checked;
    if (state.preset === "custom") scheduleSolve(true);
  });

  codeArea.addEventListener("input", () => {
    if (state.preset === "custom" && state.outTab === "inp") {
      state.customDeck = codeArea.value;
    }
  });
  codeArea.addEventListener("keydown", (ev) => {
    if ((ev.metaKey || ev.ctrlKey) && ev.key === "Enter" && state.preset === "custom") {
      ev.preventDefault();
      state.customDeck = codeArea.value;
      scheduleSolve(true);
    }
  });
  runDeckBtn.addEventListener("click", () => {
    state.customDeck = codeArea.value;
    scheduleSolve(true);
  });

  function ingestUserDeckText(text) {
    state.customDeck = text;
    state.activeDeck = text;
    document.querySelector('[data-preset="custom"]').click();
    setOutTab("inp");
    codeArea.value = text;
    scheduleSolve(true);
  }

  document.getElementById("wb-file-input").addEventListener("change", (ev) => {
    const file = ev.target.files && ev.target.files[0];
    if (!file) return;
    file.text().then(ingestUserDeckText);
  });

  const dropzone = document.getElementById("wb-dropzone");
  [dropzone, exportDrawer].filter(Boolean).forEach((zone) => {
    zone.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      zone.classList.add("is-drag");
    });
    zone.addEventListener("dragleave", () => zone.classList.remove("is-drag"));
    zone.addEventListener("drop", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      zone.classList.remove("is-drag");
      const file = ev.dataTransfer && ev.dataTransfer.files && ev.dataTransfer.files[0];
      if (file) file.text().then(ingestUserDeckText);
    });
  });

  window.addEventListener("resize", () => {
    draw3d();
    drawVna();
    drawCrossSection();
  });

  // Boot!
  if (exportDrawer) exportDrawer.open = state.preset === "custom";
  renderControls();
  scheduleSolve(true);
})();
