<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('ticket_events', function (Blueprint $table) {
            $table->ulid('id')->primary();
            $table->foreignId('ticket_id')->constrained()->cascadeOnDelete();
            $table->nullableMorphs('actor');
            $table->string('type', 40)->index();
            $table->json('payload');
            $table->timestamp('occurred_at')->useCurrent();
        });

        DB::table('ticket_events')->insert(['id' => '01HX0000000000000000000000', 'type' => 'migrated']);
    }

    public function down(): void
    {
        Schema::dropIfExists('ticket_events');
    }
};
