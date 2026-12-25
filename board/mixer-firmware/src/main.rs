//! The program of the board behind the mixer's knobs, for a Raspberry Pi Pico 2. It only joins the chip to
//! `board-mixer-watch`, which decides everything: when a knob moved, what goes into a message, which light is on. That part
//! is tested without a chip.
//!
//! Two things run here. Ten thousand times a second, an interrupt looks at the buttons, asks each converter for two of its
//! ways, and changes the lights if they have to. In the rest of the time, the main loop talks to the cable. If either of
//! them stands still for 100 ms, the chip starts again. The way it starts is the one of the button board.
#![no_std]
#![no_main]

use core::cell::RefCell;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

use board_message::mixer::Orders;
use board_message::{Flags, SIZE};
use board_mixer_watch::pins::{CONVERTERS, PINS, Use, gp};
use board_mixer_watch::{ADDRESS, Board, Display, LOOK, Looks};
use cortex_m::peripheral::DWT;
use critical_section::Mutex;
use fugit::ExtU32;
use hal::pac::{self, interrupt};
use hal::timer::{Alarm, Alarm0, CopyableTimer0};
use hal::usb::UsbBus;
use hal::watchdog::ScratchRegister::{Scratch0, Scratch1};
use rp235x_hal as hal;
use usb_device::bus::UsbBusAllocator;
use usb_device::device::{StringDescriptors, UsbDeviceBuilder, UsbDeviceState, UsbVidPid};
use usbd_hid::hid_class::{HIDClass, HidClassSettings};

/// The chip looks for this before it starts a program.
#[unsafe(link_section = ".start_block")]
#[used]
static IMAGE: hal::block::ImageDef = hal::block::ImageDef::secure_exe();

/// The crystal on the Pico 2.
const CRYSTAL: u32 = 12_000_000;
/// When the looks or the main loop stand still for this long, the chip starts again.
const HUNG: u32 = 100;
/// Says that our program was running before the watchdog started the chip again.
const MARK: u32 = 0x4b6e_6f62;

/// Our own kind of message: 64 bytes to the mixer and 20 bytes back. No keyboard and no mouse, so nothing else in the
/// computer listens to it.
#[rustfmt::skip]
const DESCRIPTOR: &[u8] = &[
    0x06, 0x00, 0xff,         // Usage page: made by us
    0x09, 0x01,               // Usage 1
    0xa1, 0x01,               // Collection
    0x15, 0x00,               //   from 0
    0x26, 0xff, 0x00,         //   to 255
    0x75, 0x08,               //   8 bits each
    0x95, SIZE as u8,         //   64 of them
    0x09, 0x01,               //   Usage 1
    0x81, 0x02,               //   to the mixer
    0x95, Orders::SIZE as u8, //   20 of them
    0x09, 0x02,               //   Usage 2
    0x91, 0x02,               //   from the mixer
    0xc0,                     // End
];
/// The number of pid.codes for private tests. It must never leave this house: see "Open" in `../../SPEC.md`.
const TEST_ID: UsbVidPid = UsbVidPid(0x1209, 0x0002);

/// The chip makes 150 million steps in a second.
const MHZ: u32 = 150;
/// Half a clock of the converters: 0.5 µs. So the clock is 1 MHz, which an MCP3208 can follow from 2.7 V on (data sheet
/// p. 3). Between two questions it needs the same pause.
const HALF: u32 = MHZ / 2;
/// Half a clock of the light chips: 0.1 µs. They could go 6 times as fast, but their wires are long.
const LIGHT_HALF: u32 = MHZ / 10;

const SELECT: u32 = 1 << gp(Use::Select);
const CLOCK: u32 = 1 << gp(Use::Clock);
const QUESTION: u32 = 1 << gp(Use::Question);
const ANSWERS: [u8; CONVERTERS] = [gp(Use::Answer(0)), gp(Use::Answer(1)), gp(Use::Answer(2))];
const LIGHTS_CLOCK: u32 = 1 << gp(Use::LightsClock);
const LIGHTS_DATA: u32 = 1 << gp(Use::LightsData);
const LIGHTS_LATCH: u32 = 1 << gp(Use::LightsLatch);
const LIGHTS_OFF: u32 = 1 << gp(Use::LightsOff);
const DISPLAY_RESET: u32 = 1 << gp(Use::DisplayReset);
const SAW: u32 = 1 << gp(Use::Saw);
const BUSY: u32 = 1 << gp(Use::Busy);

/// What the interrupt needs.
struct Eyes {
    alarm: Alarm0<CopyableTimer0>,
    next: hal::timer::Instant,
    timer: hal::Timer<CopyableTimer0>,
    sio: pac::SIO,
    turn: u8,
    /// What the light chips show. `None`: nobody told them yet.
    shown: Option<u64>,
}

static EYES: Mutex<RefCell<Option<Eyes>>> = Mutex::new(RefCell::new(None));
static BOARD: Mutex<RefCell<Option<Board>>> = Mutex::new(RefCell::new(None));
static LOOKS: AtomicU32 = AtomicU32::new(0);

#[hal::entry]
fn main() -> ! {
    let mut chip = pac::Peripherals::take().unwrap();
    // The chip also uses the watchdog to start a program that was just copied onto it. Our mark is missing then.
    let timer = chip.WATCHDOG.reason().read().timer().bit_is_set();
    let dog = hal::Watchdog::new(chip.WATCHDOG);
    let hung = timer && dog.read_scratch(Scratch1) == MARK;
    let mut dog = dog;
    let clocks = hal::clocks::init_clocks_and_plls(
        CRYSTAL,
        chip.XOSC,
        chip.CLOCKS,
        chip.PLL_SYS,
        chip.PLL_USB,
        &mut chip.RESETS,
        &mut dog,
    )
    .ok()
    .unwrap();
    let boot = another_boot(chip.ROSC, &mut dog);
    let flags = Flags(if hung { Flags::HUNG } else { 0 });

    let sio = hal::Sio::new(chip.SIO);
    // This wakes the pins up.
    let _ = hal::gpio::Pins::new(chip.IO_BANK0, chip.PADS_BANK0, sio.gpio_bank0, &mut chip.RESETS);
    // The counter of the chip's own steps gives the converters their clock.
    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    core.DWT.enable_cycle_counter();
    // From here on the pins go by their numbers in the table.
    // SAFETY: everything above has finished with these registers, and the interrupt that uses them hasn't started.
    let (io, pads, sio) = unsafe { (pac::IO_BANK0::steal(), pac::PADS_BANK0::steal(), pac::SIO::steal()) };
    wire(&io, &pads, &sio);

    let screen = begin_bus(&mut chip.RESETS, chip.I2C0);

    let mut timer = hal::Timer::new_timer0(chip.TIMER0, &mut chip.RESETS, &clocks);
    let mut alarm = timer.alarm_0().unwrap();
    let next = timer.get_counter() + LOOK.micros();
    let _ = alarm.schedule_at(next);
    alarm.enable_interrupt();
    critical_section::with(|cs| {
        BOARD.replace(cs, Some(Board::new(boot, flags)));
        EYES.replace(cs, Some(Eyes { alarm, next, timer, sio, turn: 0, shown: None }));
    });
    // SAFETY: what the interrupt needs is in its place.
    unsafe { cortex_m::peripheral::NVIC::unmask(pac::Interrupt::TIMER0_IRQ_0) };

    let bus = UsbBus::new(chip.USB, chip.USB_DPRAM, clocks.usb_clock, true, &mut chip.RESETS);
    let bus = UsbBusAllocator::new(bus);
    let mut hid = HIDClass::new_with_settings(&bus, DESCRIPTOR, 1, HidClassSettings::default());
    let names = StringDescriptors::default().manufacturer("dj-decks").product("Knob board");
    let mut cable = UsbDeviceBuilder::new(&bus, TEST_ID)
        .strings(&[names])
        .unwrap()
        .max_packet_size_0(64)
        .unwrap()
        .max_power(500)
        .unwrap()
        .build();

    // The display was held in its reset for much longer than the 3 µs that it needs.
    critical_section::with(|cs| {
        if let Some(eyes) = EYES.borrow_ref(cs).as_ref() {
            high(&eyes.sio, DISPLAY_RESET);
        }
    });

    dog.pause_on_debug(true);
    dog.start(HUNG.millis());
    dog.write_scratch(Scratch1, MARK);
    // The crate starts only a part of the chip again: its list is from the older RP2040. This is Raspberry Pi's own list
    // for the RP2350, everything but the two clocks. SAFETY: nothing else uses this register.
    unsafe { pac::PSM::steal().wdsel().write(|w| w.bits(0x01ff_fff3)) };
    let (mut looks, mut display) = (0, Display::default());
    loop {
        speak(&screen, &mut display, timer.get_counter_low());
        cable.poll(&mut [&mut hid]);
        if cable.state() == UsbDeviceState::Configured {
            let mut orders = [0; SIZE];
            if let Ok(size) = hid.pull_raw_output(&mut orders) {
                // Orders of another version change nothing, and soon the lights blink.
                with_board(|board| board.orders(timer.get_counter_low(), &orders[..size]).ok());
            }
            // As long as the last message waits in the chip, `push` says no, and this message is made again later. So
            // what goes out was true at most 1 ms before. No look may come between these three steps.
            with_board(|board| {
                if let Some(message) = board.draft()
                    && hid.push_raw_input(&message.write()).is_ok()
                {
                    board.sent(&message);
                }
            });
        }
        let now = LOOKS.load(Ordering::Relaxed);
        if now != core::mem::replace(&mut looks, now) {
            dog.feed();
        }
    }
}

fn with_board<T>(what: impl FnOnce(&mut Board) -> T) -> T {
    critical_section::with(|cs| what(BOARD.borrow_ref_mut(cs).as_mut().unwrap()))
}

#[interrupt]
fn TIMER0_IRQ_0() {
    critical_section::with(|cs| {
        let mut eyes = EYES.borrow_ref_mut(cs);
        let Some(eyes) = eyes.as_mut() else { return };
        eyes.alarm.clear_interrupt();
        high(&eyes.sio, BUSY);
        let now = eyes.timer.get_counter_low();
        let count = LOOKS.load(Ordering::Relaxed);
        // All pins in one reading, so two buttons in the same moment are the same moment.
        let pins = eyes.sio.gpio_in().read().bits();
        let turn = eyes.turn;
        let codes = [ask(&eyes.sio, 2 * turn), ask(&eyes.sio, 2 * turn + 1)];
        eyes.turn = (turn + 1) % Looks::TURNS;
        let mut board = BOARD.borrow_ref_mut(cs);
        let Some(board) = board.as_mut() else { return };
        board.look(now, &Looks { pins, turn, codes });
        // The converters are done, so what the lights do now can't disturb them.
        let lights = board.lights();
        if eyes.shown != Some(lights) {
            show(&eyes.sio, lights);
            eyes.shown = Some(lights);
        }
        if board.total() % 2 == 1 {
            high(&eyes.sio, SAW)
        } else {
            low(&eyes.sio, SAW)
        }
        LOOKS.store(count.wrapping_add(1), Ordering::Relaxed);
        eyes.next += LOOK.micros();
        if eyes.next <= eyes.timer.get_counter() || eyes.alarm.schedule_at(eyes.next).is_err() {
            // Too late for the next look, so the rhythm begins again here.
            eyes.next = eyes.timer.get_counter() + LOOK.micros();
            let _ = eyes.alarm.schedule_at(eyes.next);
        }
        low(&eyes.sio, BUSY);
    });
}

/// Asks all converters for the same way at the same moment: 19 clocks and a pause, 20 µs. `None`: this one didn't answer.
///
/// The question is five bits: a start, "one way against ground", and the number of the way. Then the converter takes one
/// clock to finish its measurement, answers with a zero, and with 12 bits (data sheet p. 21).
fn ask(sio: &pac::SIO, way: u8) -> [Option<u16>; CONVERTERS] {
    let question = 0b11000 | way;
    let mut answers = [0u16; CONVERTERS];
    let mut mark = DWT::cycle_count();
    low(sio, CLOCK | SELECT);
    for clock in 0..19 {
        if clock < 5 && question >> (4 - clock) & 1 == 1 {
            high(sio, QUESTION)
        } else {
            low(sio, QUESTION)
        }
        wait(&mut mark, HALF);
        // It put this bit on the wire half a clock ago. It needs 0.2 µs.
        let pins = sio.gpio_in().read().bits();
        high(sio, CLOCK);
        if clock >= 6 {
            for (answer, gp) in answers.iter_mut().zip(ANSWERS) {
                *answer = *answer << 1 | (pins >> gp & 1) as u16;
            }
        }
        wait(&mut mark, HALF);
        low(sio, CLOCK);
    }
    high(sio, SELECT);
    wait(&mut mark, 2 * HALF);
    // Without a converter, the resistor in the chip holds the wire high, so the zero is missing.
    answers.map(|answer| (answer >> 12 == 0).then_some(answer))
}

/// Tells the light chips all 64 lights: 13 µs. The first bit goes through the whole chain, to the last output of the last
/// chip. Until the latch, they show what they showed before.
fn show(sio: &pac::SIO, lights: u64) {
    let mut mark = DWT::cycle_count();
    for light in (0..64).rev() {
        if lights >> light & 1 == 1 {
            high(sio, LIGHTS_DATA)
        } else {
            low(sio, LIGHTS_DATA)
        }
        wait(&mut mark, LIGHT_HALF);
        high(sio, LIGHTS_CLOCK);
        wait(&mut mark, LIGHT_HALF);
        low(sio, LIGHTS_CLOCK);
    }
    wait(&mut mark, LIGHT_HALF);
    high(sio, LIGHTS_LATCH);
    wait(&mut mark, LIGHT_HALF);
    low(sio, LIGHTS_LATCH | LIGHTS_OFF);
}

/// Until so many steps of the chip after the last mark. A step that came late moves everything behind it, so no half of a
/// clock is ever shorter.
fn wait(mark: &mut u32, steps: u32) {
    while DWT::cycle_count().wrapping_sub(*mark) < steps {}
    *mark = DWT::cycle_count();
}

fn high(sio: &pac::SIO, pins: u32) {
    // SAFETY: one bit for each pin, and this register only touches the pins whose bit is 1.
    sio.gpio_out_set().write(|w| unsafe { w.bits(pins) });
}

fn low(sio: &pac::SIO, pins: u32) {
    // SAFETY: as above.
    sio.gpio_out_clr().write(|w| unsafe { w.bits(pins) });
}

/// The bus of the display: 400,000 bits in a second. The chip sends by itself from a store of 16 bytes.
fn begin_bus(resets: &mut pac::RESETS, bus: pac::I2C0) -> pac::I2C0 {
    resets.reset().modify(|_, w| w.i2c0().set_bit());
    resets.reset().modify(|_, w| w.i2c0().clear_bit());
    while resets.reset_done().read().i2c0().bit_is_clear() {}
    bus.ic_enable().write(|w| w.enable().disabled());
    bus.ic_con().write(|w| {
        w.master_mode().enabled().ic_slave_disable().slave_disabled().speed().fast().ic_restart_en().enabled();
        w.tx_empty_ctrl().enabled()
    });
    // SAFETY: an address of 7 bits, and a bit of 375 steps of the chip: 140 high and 235 low. The bus asks for 0.6 µs and
    // 1.3 µs, and a data line that holds for 0.3 µs.
    unsafe {
        bus.ic_tar().write(|w| w.ic_tar().bits(ADDRESS.into()));
        bus.ic_fs_scl_hcnt().write(|w| w.ic_fs_scl_hcnt().bits(140));
        bus.ic_fs_scl_lcnt().write(|w| w.ic_fs_scl_lcnt().bits(235));
        bus.ic_fs_spklen().write(|w| w.ic_fs_spklen().bits(7));
        bus.ic_sda_hold().modify(|_, w| w.ic_sda_tx_hold().bits(45));
    }
    bus.ic_enable().write(|w| w.enable().enabled());
    bus
}

/// Gives the bus one byte for the display, if there is room and something to say. It never waits.
fn speak(bus: &pac::I2C0, display: &mut Display, now: u32) {
    if bus.ic_raw_intr_stat().read().tx_abrt().bit_is_set() {
        // Nobody answered. Reading this makes the bus ready again.
        let _ = bus.ic_clr_tx_abrt().read().bits();
        display.failed(now);
        return;
    }
    if bus.ic_status().read().tfnf().bit_is_clear() {
        return;
    }
    let told = with_board(|board| board.told().copied());
    let Some(byte) = display.next(now, told.as_ref()) else { return };
    // SAFETY: a byte, and the bit that ends the message.
    bus.ic_data_cmd().write(|w| unsafe { w.dat().bits(byte.value).stop().bit(byte.last) });
}

/// Gives each pin its work, from the table in `board-mixer-watch`.
fn wire(io: &pac::IO_BANK0, pads: &pac::PADS_BANK0, sio: &pac::SIO) {
    for pin in PINS {
        let bit = 1 << pin.gp;
        let (input, up, output) = match pin.is {
            // The chip's own weak resistor helps too: a contact that isn't wired reads as not pressed, and a converter that
            // isn't there as ones only.
            Use::Key(_) | Use::TimeA | Use::TimeB | Use::Answer(_) => (true, true, false),
            Use::LightsClock | Use::LightsData | Use::LightsLatch | Use::LightsOff => (false, false, true),
            Use::Select | Use::Clock | Use::Question | Use::Saw | Use::Busy | Use::DisplayReset => (false, false, true),
            // An input that nobody reads. Its resistor keeps it still.
            Use::Free => (false, true, false),
            // The bus has its own resistors, and the part of the chip that drives it.
            Use::DisplayData | Use::DisplayClock => {
                pads.gpio(pin.gp.into()).modify(|_, w| {
                    w.ie().set_bit().od().clear_bit().pue().set_bit().pde().clear_bit().iso().clear_bit()
                });
                io.gpio(pin.gp.into()).gpio_ctrl().modify(|_, w| w.funcsel().i2c());
                continue;
            }
        };
        // The lights stay dark until they were told something, and the converters wait.
        if matches!(pin.is, Use::LightsOff | Use::Select) {
            high(sio, bit)
        } else {
            low(sio, bit)
        }
        // SAFETY: one bit for each pin, as above.
        if output {
            sio.gpio_oe_set().write(|w| unsafe { w.bits(bit) });
        } else {
            sio.gpio_oe_clr().write(|w| unsafe { w.bits(bit) });
        }
        pads.gpio(pin.gp.into())
            .modify(|_, w| w.ie().bit(input).od().bit(!output).pue().bit(up).pde().clear_bit().iso().clear_bit());
        io.gpio(pin.gp.into()).gpio_ctrl().modify(|_, w| w.funcsel().sio());
    }
}

/// Another number than at the last start, as far as the chip remembers it, and never 0.
fn another_boot(rosc: pac::ROSC, dog: &mut hal::Watchdog) -> u16 {
    let rosc = hal::rosc::RingOscillator::new(rosc).initialize();
    let mut mixed = dog.read_scratch(Scratch0);
    for _ in 0..64 {
        mixed = (mixed.rotate_left(5) ^ u32::from(rosc.get_random_bit())).wrapping_mul(0x9e37_79b1);
        cortex_m::asm::delay(97);
    }
    let last = dog.read_scratch(Scratch0) as u16;
    let mut boot = (mixed >> 16) as u16;
    while boot == last || boot == 0 {
        boot = boot.wrapping_add(1);
    }
    dog.write_scratch(Scratch0, boot.into());
    boot
}

/// A fault that nobody planned. The looks stop, so the chip starts again within 100 ms, and says so. Before the watchdog
/// runs, at the very start, the board stays silent instead, and the mixer shows that.
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    loop {
        cortex_m::asm::nop();
    }
}
