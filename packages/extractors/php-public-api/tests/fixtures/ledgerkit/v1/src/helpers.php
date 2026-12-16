<?php

namespace Acme\Ledger {
    const VERSION = '1.0';

    function open_ledger(string $name): Ledger
    {
        return new Ledger($name);
    }
}

namespace {
    use Acme\Ledger\Ledger;

    if (! function_exists('ledger')) {
        /**
         * The default ledger.
         */
        function ledger(): Ledger
        {
            return Ledger::$default ??= new Ledger('default');
        }
    }
}
