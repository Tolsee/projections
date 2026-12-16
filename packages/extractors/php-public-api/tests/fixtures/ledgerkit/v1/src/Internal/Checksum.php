<?php

namespace Acme\Ledger\Internal;

/**
 * Checksums for stored ledgers.
 *
 * @internal
 */
final class Checksum
{
    public static function of(string $text): string
    {
        return hash('sha256', $text);
    }
}
