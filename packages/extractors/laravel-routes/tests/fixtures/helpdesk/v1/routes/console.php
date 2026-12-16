<?php

use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Schedule;

Artisan::command('tickets:close-stale', function () {
    $this->info('Closing stale tickets');
})->purpose('Close tickets nobody answered in 30 days');

Schedule::command('tickets:close-stale')->daily();
