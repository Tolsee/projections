<?php

namespace Acme\Ledger\Formats;

use Acme\Ledger\Ledger;

class CsvWriter extends Writer
{
    public function __construct(private string $separator = ',')
    {
    }

    public function write(Ledger $ledger, $stream): int
    {
        return fwrite($stream, $this->header());
    }
}
