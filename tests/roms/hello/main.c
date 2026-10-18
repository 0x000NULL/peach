/* hello: the app golden. Reaches main, says hello in the TTY, marks itself passed and beats
   forever. MIT. */
#include "mrt.h"

int main(void)
{
    tty_init();
    tty_print("hello from peach\n");
    tty_done(1);
    for (;;)
        tty_beat();
    return 0;
}
