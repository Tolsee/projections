<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::rename('tags', 'labels');

        Schema::table('comments', function (Blueprint $table) {
            $table->renameColumn('internal', 'is_internal');
        });
    }

    public function down(): void
    {
        Schema::rename('labels', 'tags');
    }
};
