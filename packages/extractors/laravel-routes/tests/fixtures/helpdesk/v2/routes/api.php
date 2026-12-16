<?php

use App\Http\Controllers\Api\V1;
use Illuminate\Support\Facades\Route;

Route::prefix('v1')->name('api.v1.')->middleware('auth:sanctum')->group(function () {
    Route::apiResource('tickets', V1\TicketController::class);
    Route::apiResource('tickets.comments', V1\TicketCommentController::class)->only(['index', 'store']);
    Route::get('/me', V1\CurrentUserController::class)->name('me');
});

Route::prefix('v2')->name('api.v2.')->middleware(['auth:sanctum', 'ability:tickets:read'])->group(function () {
    Route::apiResource('tickets', \App\Http\Controllers\Api\V2\TicketController::class)->only(['index', 'show']);
});

Route::get('/status', fn () => ['ok' => true])->withoutMiddleware('throttle:api');
