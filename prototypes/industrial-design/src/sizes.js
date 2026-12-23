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
