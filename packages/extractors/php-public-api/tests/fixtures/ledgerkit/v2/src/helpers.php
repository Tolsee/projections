<?php

namespace Acme\Ledger {
    const VERSION = '2.0';

    function open_ledger(string $name, Kind $kind = Kind::Credit): Ledger
    {
        return new Ledger($name, $kind);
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
