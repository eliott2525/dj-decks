// All numbers in millimetres (weights in kg, angles in degrees).
// Sources, and which numbers are estimates: see SIZES.md. Each comment names the row there.
export const SIZES = {
  hand: {
    // Min = 5th percentile woman. Max = 95th percentile man.
    indexTipMin: 16, // H1 (width at the middle joint, the tip is a little narrower)
    indexTipMax: 23, // H1
    thumbMin: 17, // H2
    thumbMax: 26, // H2
    handBreadthMin: 69, // H3
    handBreadthMax: 96, // H3
    handBreadthWithThumbMax: 114, // H3
    handLengthMin: 159, // H4
    handLengthMax: 210, // H4
    thumbIndexSpanMin: 100, // H5 estimate
    thumbIndexSpanMax: 145, // H5 estimate
    thumbRingSpanMin: 109, // H5
    thumbRingSpanMax: 162, // H5
  },
  spacing: {
    // "Gap" is edge to edge. "Centre" is centre to centre.
    buttonDiameterMin: 10, // S1
    buttonDiameterPreferred: 15, // S1 estimate
    thumbButtonDiameterMin: 19, // S1
    buttonGapMin: 6, // S2
    buttonGapPreferred: 13, // S2
    knobDiameterMin: 10, // S3
    knobDiameterPreferred: 17, // S3
    knobGapMin: 16, // S4
    knobGapPreferred: 25, // S4
    sliderCentreMin: 35, // S5
    sliderCentrePreferred: 43, // S5
    sliderCapGapMin: 13, // S5
    buttonToKnobGap: 13, // S6
  },
  wheel: {
    cdj3000: 206, // W1
    cdj2000nxs2: 206, // W2
    sc6000: 216, // W3
    smallPortable: 138.2, // W4 XDJ-700
    smallController: 111.6, // W5 DDJ-FLX4
    record7inch: 174.6, // W6
    record12inch: 301.6, // W7
    cdj3000Box: { width: 329, depth: 453, height: 118, kg: 5.5 }, // W8
    cdj2000nxs2Box: { width: 320, depth: 414.4, height: 113.2, kg: 5.7 }, // W9
    sc6000Box: { width: 320, depth: 419, height: 135, kg: 3.99 }, // W10
    djmA9Box: { width: 407.4, depth: 458.3, height: 107.9, kg: 10.2 }, // W11
    model1Box: { width: 320, depth: 370, height: 115, kg: 5.4 }, // W12
    xone96Box: { width: 336, depth: 410, height: 109, kg: 7 }, // W13
    cdj3000xBox: { width: 344.6, depth: 490.4, height: 130.1, kg: 6 }, // W14
  },
  slider: {
    // depth = plastic body below the panel. depthWithPins = body and solder pins.
    body45: { length: 60, width: 9.3, depth: 7, depthWithPins: 10.5 }, // L1
    body60: { length: 75, width: 9.3, depth: 7, depthWithPins: 10.5 }, // L2
    body100: { length: 128, width: 9.3, depth: 7, depthWithPins: 10.5 }, // L3
    bigBody60: { length: 88, width: 16, depth: 8, depthWithPins: 18.5 }, // L6
    bigBody100: { length: 128, width: 16, depth: 8, depthWithPins: 18.5 }, // L6
    slotWidth: 3, // L4
    slotExtraLength: 7, // L4 slot length = travel + this
    capWidth: 10, // L5 along the travel
    capLength: 21, // L5 across the travel
    capHeight: 11, // L5 estimate
  },
  key: {
    cutout: 13.8, // K1
    flange: 15, // K1
    pitchX: 18, // K2
    pitchY: 17, // K2
    capX: 17.5, // K2
    capY: 16.5, // K2
    travel: 3, // K3
    abovePlate: 5.8, // K4 top of the stem, without a cap
    belowPlate: 2.2, // K5
    pinsBelowPlate: 5.2, // K5
  },
  knob: {
    potBody: 10, // P1
    potDepth: 6.8, // P1
    potShaft: 6, // P2
    encoderBody: 13.4, // P3 longest side, the other side is 12.5
    encoderDepth: 6.5, // P3
    encoderShaft: 6, // P4
    mixerKnobDiameter: 16.7, // P5
    mixerSmallKnobDiameter: 13, // P5
    mixerKnobPitch: 32.4, // P6 front to back, DJM-A9
    mixerKnobPitchTight: 25, // P6 front to back, Xone:96
    mixerChannelPitch: 43, // P7 side to side, DJM-A9
    mixerChannelPitchTight: 35, // P7 side to side, Xone:96
  },
  screen: {
    // aw, ah = lit area. ow, oh, od = outside size, od with the board and standoffs. px, py = pixels.
    seven1024: { aw: 154.88, ah: 86.72, ow: 192.96, oh: 110.76, od: 15, px: 1024, py: 600 }, // D1
    seven1280: { aw: 151.8, ah: 95.1, ow: 170.18, oh: 104.2, od: 15, px: 1280, py: 800 }, // D2
    bar79: { aw: 191.08, ah: 60.4, ow: 207.78, oh: 69.8, od: 15, px: 1280, py: 400 }, // D3
    bar88: { aw: 219.88, ah: 55.72, ow: 240.5, oh: 68, od: 16, px: 1920, py: 480 }, // D4
    five: { aw: 110.32, ah: 62.28, ow: 126.9, oh: 70.7, od: 13, px: 1280, py: 720 }, // D5
    round34: { active: 87.6, outside: 115, od: 17, px: 800, py: 800 }, // D6
    round50: { active: 127.6, outside: 150, od: 18, px: 1080, py: 1080 }, // D7
    round70: { active: 178.15, outside: 203.34, od: 18, px: 1080, py: 1080 }, // D8
  },
  port: {
    usbA: { width: 14.5, height: 7 }, // O1 estimate
    usbC: { width: 9.5, height: 3.6 }, // O2 estimate
    usbCPlugRoom: { width: 16, height: 10 }, // O2 free space for the plug
    xlrD: { hole: 24, flangeWidth: 26, flangeHeight: 31, depth: 22 }, // O3
    dSizeDepth: { usbA: 35.5, ethernet: 34.6, jack635: 29, rca: 28.3 }, // O3 behind the panel
    jack635: { hole: 11, nut: 15 }, // O4 estimate
    jack35: { hole: 6.5, nut: 9 }, // O5 estimate
    rcaPair: { hole: 9, pitch: 14 }, // O6 estimate
    ethernet: { width: 16, height: 14 }, // O7 estimate
    powerSwitch: { width: 19.3, height: 12.9 }, // O8
  },
  board: {
    pi5Length: 85, // B1
    pi5Width: 56, // B1
    pi5HeightWithCooler: 20, // B2 estimate
    coolerHeight: 13.7, // B2
  },
  inside: {
    // What stands and hangs in the boxes of the second round. Rows N1 to N23 in SIZES.md.
    air: 8, // N16 free air above the cooler, estimate
    // N1 the 9 inch panel from behind. `at`: how far the middle of a part is from the middle of the glass, seen from the front: to the right, towards you.
    panel: { glass: 0.7, back: 8.9, plate: { w: 213.38, d: 131.88, at: [1.32, 4.04] }, pillars: { w: 196, d: 121.45, at: [1.18, 6.28], deep: 13.1 }, bumps: { deep: 13.2, z: 2.2, list: [[66.46, 40.46, 6.2], [40.49, 80.46, 82.2]] }, computer: { w: 58, d: 49.02, at: [-8.82, 2.2], deep: 16.1 } },
    computer: { w: 85, d: 56, board: 1.4, sockets: 16, pins: 3, over: 3, cooler: 13.7, usbC: 11.2, ribbon: 52, holes: 32.5, header: { w: 51, d: 5, x: 32.5, y: 52.5 }, fins: { w: 60, d: 42, x: 35, y: 27 } }, // N2. `holes`: from the left end to the middle of the four holes. `over`: how far the USB sockets stick out. `ribbon`: estimate
    plug: { w: 16, h: 10, long: 25 }, // O2 a USB-C plug and the start of its cable, `long` is an estimate
    ribbon: { w: 18, h: 12, long: 12 }, // N14 estimate: the flat cable of the screen
    leads: 30, // N14 estimate: plugs in the USB sockets of the computer
    sound: { w: 65, d: 65.7, h: 21.7, below: 7.1, edge: 56, barrel: 9.7, rca: 10.35, axis: 9.64 }, // N3. `rca`: the two sockets are this far from the middle of the board
    stack: { w: 65, d: 59, h: 32.3, below: 8.6, between: 12 }, // N4 one board is read, the pair is an estimate
    phonoPlug: { w: 30, h: 12, long: 38 }, // N14 estimate
    miniPlug: { w: 52, h: 9, long: 28 }, // N14 estimate
    power: { w: 40.6, d: 20.3, h: 12 }, // N5 the board is read, the height with its cable clamps is an estimate
    reader: { w: 70, d: 30, h: 9 }, // N7 estimate, around a board of 51 x 21
    bearing: { shaft: 15, ball: 21, r: 26, foot: 36 }, // N8 radius. The ball bearing is read, the holder is an estimate
    sensor: { w: 22, h: 5 }, // N9 the board is read, the thickness is an estimate
    flat: { w: 50.8, t: 0.9, base: 2.5, plug: { w: 56, d: 6.5, h: 8 }, pins: 7, bend: 3, turn: 8 }, // N17 the flat cable between the computer and the sound card, estimate. `plug`: on the pins of the computer. `pins`: height of the plug below the sound card. `turn`: how far the cable comes out before it is flat
    screw: { d: 3, head: 2.85, high: 1.65, hold: 4, wall: 0.9 }, // N18 M3, button head: radius and height. `hold`: least thread in the metal. `wall`: least metal around it
    small: { d: 2.5, head: 2.35, high: 1.4, hold: 3 }, // N19 M2.5, into the pillars of the panel, estimate
    bracket: { strip: 2, wide: 12, block: 8, free: 1.8 }, // N19 the strip and the small block that hold the panel. `free`: between the block and the hole for the glass
    nut: { r: 5.8, wall: 1.5, free: 0.5 }, keyBoard: 6, netBend: 20, usbBend: 10, // N20 to N22 room for what is not drawn, estimate. `nut`: under a knob, with the wall of the knob and the air around the nut
    // Bodies behind the wall. `deep` counts from the outside of the wall, `behind` is room for wires. `face`: what you see outside, wide and high.
    socket: {
      power: { r: 9.6, deep: 28, behind: 8, face: [17.6, 17.6] }, // N10 estimate
      jack: { w: 16, h: 16, deep: 26, behind: 8, face: [12.8, 12.8] }, // N11 estimate
      ethernet: { w: 17, h: 15, deep: 21.2, behind: 12, face: [15.4, 13] }, // N12 estimate. The cable is soldered on: a plug would need about 25
      rca: { w: 33.5, h: 15.5, deep: 28.3, behind: 8, pitch: 18, face: [29.2, 11.2] }, // N13 a pair, 18 centre to centre
      xlr: { r: 12, deep: 22, behind: 10, face: [26, 31] }, // O3
    },
  },
  desk: {
    boothHeight: 1000, // T1
    boothHeightMin: 900, // T1
    boothHeightMax: 1100, // T1
    tableHeight: 740, // T2
    screenTiltMin: 15, // T3 degrees from flat, estimate
    screenTiltPreferred: 30, // T3 degrees from flat, estimate
    screenTiltMax: 45, // T3 degrees from flat, estimate
  },
};
