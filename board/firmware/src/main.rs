//! The program of the button board, for a Raspberry Pi Pico 2. It only joins the chip to `board-watch`, which decides
//! everything: what a press is, what goes into a message, and when. That part is tested without a chip.
//!
//! Two things run here. Ten thousand times a second, an interrupt looks at everything that is wired. In the rest of the
//! time, the main loop talks to the cable. If either of them stands still for 100 ms, the chip starts again.
#![no_std]
#![no_main]

use core::cell::RefCell;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

use board_message::{Button, Flags, Orders, SIZE};
use board_watch::pins::{PINS, STEADY_SUPPLY, Use, gp};
use board_watch::{Board, LOOK, Looks, Sensor};
use critical_section::Mutex;
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::{MODE_1, SpiBus};
use fugit::{ExtU32, RateExtU32};
use hal::gpio::bank0::{Gpio16, Gpio17, Gpio18, Gpio19};
use hal::gpio::{FunctionSioOutput, FunctionSpi, Pin, PullDown, PullNone, PullUp};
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
const MARK: u32 = 0x4465_636b;

/// Our own kind of message: 64 bytes to the player and 8 bytes back. No keyboard and no mouse, so nothing else on the
/// player listens to it.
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
    0x81, 0x02,               //   to the player
    0x95, Orders::SIZE as u8, //   8 of them
    0x09, 0x02,               //   Usage 2
    0x91, 0x02,               //   from the player
    0xc0,                     // End
];
/// The number of pid.codes for private tests. It must never leave this house: see "Open" in `../SPEC.md`.
const TEST_ID: UsbVidPid = UsbVidPid(0x1209, 0x0001);

type SpiPins =
    (Pin<Gpio19, FunctionSpi, PullNone>, Pin<Gpio16, FunctionSpi, PullUp>, Pin<Gpio18, FunctionSpi, PullNone>);
type Spi = hal::Spi<hal::spi::Enabled, pac::SPI0, SpiPins, 16>;

// The chip fixes which pins these can be, so the types above can't read the table. This stops the build when it changes.
const _: () = assert!(
    gp(Use::SensorOut) == 16 && gp(Use::SensorSelect) == 17 && gp(Use::SensorClock) == 18 && gp(Use::SensorIn) == 19
);

/// What the interrupt needs.
struct Eyes {
    alarm: Alarm0<CopyableTimer0>,
    next: hal::timer::Instant,
    timer: hal::Timer<CopyableTimer0>,
    adc: pac::ADC,
    sio: pac::SIO,
    spi: Spi,
    sensor: Sensor,
    select: Pin<Gpio17, FunctionSioOutput, PullDown>,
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
    let pins = hal::gpio::Pins::new(chip.IO_BANK0, chip.PADS_BANK0, sio.gpio_bank0, &mut chip.RESETS);
    let spi_pins = (pins.gpio19.reconfigure::<FunctionSpi, _>(), pins.gpio16.reconfigure(), pins.gpio18.reconfigure());
    let mut select = pins.gpio17.into_push_pull_output();
    let _ = select.set_high();
    let spi = hal::Spi::<_, _, _, 16>::new(chip.SPI0, spi_pins).init(
        &mut chip.RESETS,
        hal::Clock::freq(&clocks.peripheral_clock),
        5.MHz(),
        MODE_1,
    );
    let adc = hal::Adc::new(chip.ADC, &mut chip.RESETS).free();
    // From here on the pins go by their numbers in the table.
    // SAFETY: everything above has finished with these registers, and the interrupt that uses them hasn't started.
    let (io, pads, sio) = unsafe { (pac::IO_BANK0::steal(), pac::PADS_BANK0::steal(), pac::SIO::steal()) };
    wire(&io, &pads, &sio);

    let mut timer = hal::Timer::new_timer0(chip.TIMER0, &mut chip.RESETS, &clocks);
    let mut alarm = timer.alarm_0().unwrap();
    let next = timer.get_counter() + LOOK.micros();
    let _ = alarm.schedule_at(next);
    alarm.enable_interrupt();
    critical_section::with(|cs| {
        BOARD.replace(cs, Some(Board::new(boot, flags)));
        EYES.replace(cs, Some(Eyes { alarm, next, timer, adc, sio, spi, sensor: Sensor::default(), select }));
    });
    // SAFETY: what the interrupt needs is in its place.
    unsafe { cortex_m::peripheral::NVIC::unmask(pac::Interrupt::TIMER0_IRQ_0) };

    let bus = UsbBus::new(chip.USB, chip.USB_DPRAM, clocks.usb_clock, true, &mut chip.RESETS);
    let bus = UsbBusAllocator::new(bus);
    let mut hid = HIDClass::new_with_settings(&bus, DESCRIPTOR, 1, HidClassSettings::default());
    let names = StringDescriptors::default().manufacturer("dj-decks").product("Button board");
    let mut cable = UsbDeviceBuilder::new(&bus, TEST_ID)
        .strings(&[names])
        .unwrap()
        .max_packet_size_0(64)
        .unwrap()
        .max_power(100)
        .unwrap()
        .build();

    dog.pause_on_debug(true);
    dog.start(HUNG.millis());
    dog.write_scratch(Scratch1, MARK);
    // The crate starts only a part of the chip again: its list is from the older RP2040. This is Raspberry Pi's own list
    // for the RP2350, everything but the two clocks. SAFETY: nothing else uses this register.
    unsafe { pac::PSM::steal().wdsel().write(|w| w.bits(0x01ff_fff3)) };
    let mut looks = 0;
    loop {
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
        let now = eyes.timer.get_counter_low();
        let count = LOOKS.load(Ordering::Relaxed);
        // All pins in one reading, so two buttons in the same moment are the same moment.
        let pins = eyes.sio.gpio_in().read().bits();
        let tempo = [measure(&eyes.adc, gp(Use::Tempo(1))), measure(&eyes.adc, gp(Use::Tempo(2)))];
        let angle = ask(&mut eyes.sensor, &mut eyes.spi, &mut eyes.select);
        let mut board = BOARD.borrow_ref_mut(cs);
        let Some(board) = board.as_mut() else { return };
        board.look(now, &Looks { pins, tempo, angle });
        show(&eyes.sio, board);
        LOOKS.store(count.wrapping_add(1), Ordering::Relaxed);
        eyes.next += LOOK.micros();
        if eyes.next <= eyes.timer.get_counter() || eyes.alarm.schedule_at(eyes.next).is_err() {
            // Too late for the next look, so the rhythm begins again here.
            eyes.next = eyes.timer.get_counter() + LOOK.micros();
            let _ = eyes.alarm.schedule_at(eyes.next);
        }
    });
}

/// One measurement of the tempo slider takes 2 µs.
fn measure(adc: &pac::ADC, gp: u8) -> u16 {
    // SAFETY: GP26 is input 0 of the converter, and GP27 is input 1. The table has only these two.
    adc.cs().modify(|_, w| unsafe { w.ainsel().bits(gp - 26).start_once().set_bit() });
    while adc.cs().read().ready().bit_is_clear() {}
    adc.result().read().result().bits()
}

/// One question to the sensor of the wheel, and the answer to the one before. Takes about 5 µs.
fn ask(sensor: &mut Sensor, spi: &mut Spi, select: &mut impl OutputPin) -> Option<u16> {
    let mut word = [sensor.question()];
    let _ = select.set_low();
    // It needs 350 ns before the clock begins.
    cortex_m::asm::delay(60);
    let done = spi.transfer_in_place(&mut word).and_then(|()| spi.flush());
    let _ = select.set_high();
    done.ok()?;
    sensor.answer(word[0])
}

/// The lights, the test pin, and the power of the touch board.
fn show(sio: &pac::SIO, board: &Board) {
    let lights = board.lights();
    for pin in PINS {
        let on = match pin.is {
            Use::Light(button) => lights >> button.number() & 1 == 1,
            Use::Saw => board.total() % 2 == 1,
            Use::HandPower => board.touch_power(),
            _ => continue,
        };
        put(sio, pin.gp, on);
    }
}

fn put(sio: &pac::SIO, gp: u8, high: bool) {
    // SAFETY: one bit for each pin, and these registers only touch the pins whose bit is 1.
    if high {
        sio.gpio_out_set().write(|w| unsafe { w.bits(1 << gp) });
    } else {
        sio.gpio_out_clr().write(|w| unsafe { w.bits(1 << gp) });
    }
}

/// Gives each pin its work, from the table in `board-watch`.
fn wire(io: &pac::IO_BANK0, pads: &pac::PADS_BANK0, sio: &pac::SIO) {
    let set = |gp: u8, input: bool, up: bool, output: bool| {
        put(sio, gp, false);
        // SAFETY: one bit for each pin, as above.
        if output {
            sio.gpio_oe_set().write(|w| unsafe { w.bits(1 << gp) });
        } else {
            sio.gpio_oe_clr().write(|w| unsafe { w.bits(1 << gp) });
        }
        pads.gpio(gp.into())
            .modify(|_, w| w.ie().bit(input).od().bit(!output).pue().bit(up).pde().clear_bit().iso().clear_bit());
        io.gpio(gp.into()).gpio_ctrl().modify(|_, w| w.funcsel().sio());
    };
    for pin in PINS {
        match pin.is {
            // The chip's own weak resistor helps too: a contact that isn't wired reads as not pressed.
            Use::Key(_) | Use::BrowseA | Use::BrowseB => set(pin.gp, true, true, false),
            Use::Hand => set(pin.gp, true, false, false),
            Use::Light(_) | Use::Saw | Use::HandPower => set(pin.gp, false, false, true),
            // An input that nobody reads. Its resistor keeps it still.
            Use::Free => set(pin.gp, false, true, false),
            // For the converter, everything digital is off.
            Use::Tempo(_) => {
                pads.gpio(pin.gp.into()).modify(|_, w| {
                    w.ie().clear_bit().od().set_bit().pue().clear_bit().pde().clear_bit().iso().clear_bit()
                });
                io.gpio(pin.gp.into()).gpio_ctrl().modify(|_, w| w.funcsel().null());
            }
            Use::SensorOut | Use::SensorSelect | Use::SensorClock | Use::SensorIn => {}
        }
    }
    set(STEADY_SUPPLY, false, false, true);
    put(sio, STEADY_SUPPLY, true);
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
/// runs, at the very start, the board stays silent instead, and the player shows that.
#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    loop {
        cortex_m::asm::nop();
    }
}

// Every button that has a light must fit in the 16 bits of the orders.
const _: () = assert!((Button::Play as u8) < 16 && (Button::Cue as u8) < 16);
