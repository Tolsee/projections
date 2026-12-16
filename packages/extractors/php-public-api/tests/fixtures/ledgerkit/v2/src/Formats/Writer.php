<?php

namespace Acme\Ledger\Formats;

use Acme\Ledger\Ledger;

abstract class Writer
{
    abstract public function write(Ledger $ledger, $stream): int;

    protected function header(): string
    {
        return '';
    }
}
