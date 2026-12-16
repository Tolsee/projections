<?php

use Illuminate\Support\Facades\Route;

Route::get('/partners/{partner}', [\App\Http\Controllers\PartnerController::class, 'show']);
