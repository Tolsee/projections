<?php

namespace Acme\Ledger\Formats;

use Acme\Ledger\Ledger;

final class JsonWriter extends Writer
{
    public function __construct(public int $flags = JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR)
    {
    }

    public function write(Ledger $ledger, $stream): int
    {
        return fwrite($stream, json_encode($ledger->rows(), $this->flags));
    }

    protected function header(): string
    {
        return '';
    }
}
