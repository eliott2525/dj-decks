/* The Pico 2: 4 MB of flash, and 512 KB of memory in one piece. */
MEMORY {
    FLASH : ORIGIN = 0x10000000, LENGTH = 4096K
    RAM : ORIGIN = 0x20000000, LENGTH = 512K
}

/* The chip only starts a program that has this block in its first 4 KB. */
SECTIONS {
    .start_block : ALIGN(4)
    {
        __start_block_addr = .;
        KEEP(*(.start_block));
        . = ALIGN(8);
    } > FLASH
} INSERT AFTER .vector_table;

_stext = ADDR(.start_block) + SIZEOF(.start_block);

/* The whole program runs from the memory and not from the flash. The first step into a part of the flash that wasn't used
   for a while takes up to a microsecond, and a look of 100 of them has many such steps, and the clock of the converters would lose a part of a half. The start of cortex-m-rt copies
   everything up to `__edata`, so this needs no code of its own. What runs before that copy stays in the flash. */
SECTIONS {
    .before_the_copy : ALIGN(4)
    {
        *(.text.DefaultPreInit);
        . = ALIGN(4);
    } > FLASH
} INSERT AFTER .text;
SECTIONS {
    .code_in_memory : ALIGN(8)
    {
        *(.text.*);
        *(.rodata .rodata.*);
        . = ALIGN(4);
    } > RAM AT>FLASH
} INSERT AFTER .data;
